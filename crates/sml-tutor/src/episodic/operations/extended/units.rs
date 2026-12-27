//! Exact ratios to a base unit. Never convert money between currencies
//! or calendar months to days. A noun is not an implicit exchange rate.
use super::number::N;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Unit {
    pub kind: &'static str,
    pub factor: N,
}
impl Unit {
    pub fn from(w: &str) -> Option<Self> {
        let (kind, a, b) = match w {
            "second" | "seconds" | "sec" | "seconde" | "secondes" | "s" => ("time", 1, 1),
            "minute" | "minutes" | "min" | "mins" => ("time", 60, 1),
            "h" | "hrs" | "hr" | "hour" | "hours" | "heure" | "heures" => ("time", 3600, 1),
            "day" | "days" | "jour" | "jours" | "journée" | "journées" => ("time", 86400, 1),
            "week" | "weeks" | "semaine" | "semaines" => ("time", 604800, 1),
            "month" | "months" | "mois" => ("calendar", 1, 1),
            "year" | "years" | "an" | "ans" | "année" | "années" => ("calendar", 12, 1),
            "mm" | "millimeters" | "millimètres" => ("length", 1, 1000),
            "cm" | "centimeters" | "centimètres" | "centimètre" | "centimeter" => {
                ("length", 1, 100)
            }
            "m" | "meter" | "meters" | "metre" | "metres" | "mètre" | "mètres" => {
                ("length", 1, 1)
            }
            "km" | "kilometers" | "kilometres" | "kilomètres" | "kilomètre" | "kilometer" => {
                ("length", 1000, 1)
            }
            "mile" | "miles" => ("length", 1609344, 1000),
            "foot" | "feet" | "ft" => ("length", 3048, 10000),
            "inch" | "inches" | "pouces" => ("length", 254, 10000),
            "yard" | "yards" => ("length", 9144, 10000),
            "mg" | "milligrammes" | "milligrams" => ("mass", 1, 1000),
            "g" | "grams" | "gram" | "grammes" | "gramme" => ("mass", 1, 1),
            "kg" | "kgs" | "kilo" | "kilos" | "kilogram" | "kilograms" | "kilogrammes"
            | "kilogramme" => ("mass", 1000, 1),
            "tonne" | "tonnes" => ("mass", 1_000_000, 1),
            "lb" | "lbs" | "pounds" | "pound" => ("mass", 45359237, 100000),
            "oz" | "ounce" | "ounces" => ("mass", 45359237, 1600000),
            "ml" | "milliliters" | "millilitres" => ("volume", 1, 1),
            "cl" | "centilitres" => ("volume", 10, 1),
            "dl" | "décilitres" => ("volume", 100, 1),
            "l" | "liter" | "liters" | "litre" | "litres" => ("volume", 1000, 1),
            "usd" | "$" | "dollar" | "dollars" | "bucks" => ("usd", 1, 1),
            "cent" | "cents" | "¢" => ("usd", 1, 100),
            "eur" | "€" | "euro" | "euros" => ("eur", 1, 1),
            "centimes" | "centime" => ("eur", 1, 100),
            "gbp" | "£" => ("gbp", 1, 1),
            "pence" | "penny" | "pennies" => ("gbp", 1, 100),
            _ => return None,
        };
        Some(Self {
            kind,
            factor: N::new(a, b)?,
        })
    }
    pub fn money(self) -> bool {
        matches!(self.kind, "usd" | "eur" | "gbp")
    }
    pub fn convert(self, n: N, to: Self) -> Option<N> {
        if self.kind != to.kind {
            return None;
        }
        n.mul(self.factor.div(to.factor)?)
    }
}
