//! Optional independent numerical reference for the SML reader.
//! Build against Memorithm/scirust dca85566757b298f5dc6ddfa1dcc39e516ae70c6
//! using the commands in docs/SML-TUTOR-RELATIONS-NUMERIQUES.md.
use scirust_units::{Dimension as D, Quantity as Q};

fn check(target: Q, unit: Q) -> i64 {
    let count = target.div(&unit).unwrap();
    assert_eq!(count.dim, D::DIMENSIONLESS);
    assert!((count.value - count.value.round()).abs() < 1e-8);
    count.value.round() as i64
}
fn amount(rate: Q, period: Q, duration: Q) -> Q {
    assert_eq!(duration.dim, D::TIME);
    rate.div(&period).unwrap().try_mul(&duration).unwrap()
}
fn main() {
    let hour = Q::seconds(3600.0);
    let minute = Q::seconds(60.0);
    let km = Q::meters(1000.0);
    let gram = Q::kilograms(0.001);
    let liter = Q::new(0.001, D::VOLUME);
    for index in 2..=25 {
        let n = f64::from(index);
        let x = km.scale(6.0 * n);
        let y = km.scale(6.0 * (n + 3.0));
        let m = 10 * (1 + index % 4);
        let k = if index % 2 == 0 { m } else { 2 * m };
        let t1 = minute.scale(f64::from(m));
        let t2 = minute.scale(f64::from(k));
        let d1 = amount(x, hour, t1);
        let d2 = amount(y, hour, t2);
        let distance = d1.try_add(&d2).unwrap();
        let speed = distance.div(&t1.try_add(&t2).unwrap()).unwrap();
        let legs=format!("The van travels {} km per hour for {m} minutes. Then it travels {} km per hour for {k} minutes.",6*index,6*(index+3));
        println!(
            "{legs}\tWhat total distance does the van cover in meters?\t{}",
            check(distance, Q::meters(1.0))
        );
        println!(
            "{legs}\tWhat is the average speed in kilometers per hour?\t{}",
            check(speed, km.div(&hour).unwrap())
        );
        let french=format!("Pendant {m} minutes le train roule à {} km par heure. Il roule ensuite à {} km par heure pendant {k} minutes.",6*index,6*(index+3));
        println!(
            "{french}\tQuelle distance totale en kilomètres parcourt le train ?\t{}",
            check(distance, km)
        );
        let third = amount(Q::meters(n), Q::seconds(1.0), minute);
        println!("{french} Enfin il roule à {index} mètres par seconde pendant 60 secondes.\tQuelle est la distance totale en mètres ?\t{}",check(distance.try_add(&third).unwrap(),Q::meters(1.0)));
        let mass = amount(gram.scale(2.0 * n), minute, Q::seconds(90.0));
        let other = amount(Q::kilograms(n), hour, minute.scale(3.0));
        println!("A machine processes {} grams per minute for 90 seconds. Then it processes {index} kg per hour for 3 minutes.\tWhat total mass in grams did the machine process?\t{}",2*index,check(mass.try_add(&other).unwrap(),gram));
        let a = amount(liter.scale(2.0 * n), minute, Q::seconds(30.0));
        let b = amount(liter.scale(3.0 * n), hour, minute.scale(20.0));
        println!("Une pompe verse {} litres par minute pendant 30 secondes. Elle verse ensuite {} litres par heure pendant 20 minutes.\tQuel volume total a été versé en millilitres ?\t{}",2*index,3*index,check(a.try_add(&b).unwrap(),liter.scale(0.001)));
        let flow = liter.scale(n).div(&minute).unwrap();
        let elapsed = liter.scale(4.0 * n).div(&flow).unwrap();
        println!("The pump delivers {index} liters per minute. The tank receives {} liters.\tHow many seconds does the delivery take?\t{}",4*index,check(elapsed,Q::seconds(1.0)));
        let velocity = km.scale(12.0 * n).div(&hour).unwrap();
        let duration = km.scale(3.0 * n).div(&velocity).unwrap();
        println!("Le vélo roule à {} km par heure. Il parcourt {} kilomètres.\tCombien de minutes dure le trajet ?\t{}",12*index,3*index,check(duration,minute));
        assert!(mass.try_add(&a).is_err());
        assert!(distance.try_add(&mass).is_err());
        println!("A pump delivers {index} liters per minute for 30 minutes. Then it dispenses 3 kg per minute for 5 minutes.\tWhat total volume in liters did the pump deliver?\tI don't know.");
        println!("The van travels {} km per hour for 30 minutes. It carries 20 kg per hour for 2 hours.\tWhat is the total distance in meters?\tI don't know.",6*index);
    }
}
