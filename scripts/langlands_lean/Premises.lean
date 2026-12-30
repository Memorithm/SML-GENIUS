import Lean

open Lean Meta

/- Occurrence labels for a subproof with precisely its enclosing telescope.
   Only closed terms relative to the theorem parameters are eligible. No
   distractor proposition is introduced. Keep direct references separate. -/
namespace SmlTrace

def intermediate (n : Name) : MetaM Unit := do
  let env ← getEnv
  let some (.thmInfo info) := env.find? n | throwError "expected theorem {n}"
  forallTelescope info.type fun xs _ => do
    let mut body := info.value
    let mut hypotheses := #[]
    for x in xs do
      if !body.isLambda then return ()
      body := body.bindingBody!.instantiate1 x
      let tx ← inferType x
      if ← isProp tx then
        hypotheses := hypotheses.push (x.fvarId!, toString (← ppExpr tx))
    if hypotheses.size < 2 then return ()
    let hs := hypotheses
    let root := body
    root.forEach fun e => do
      if e == root || e.hasLooseBVars || !(e.isApp || e.isFVar) then return ()
      if !hs.any (fun h => e.containsFVar h.1) then return ()
      let ty ← inferType e
      unless ← isProp ty do return ()
      let goal := toString (← ppExpr ty)
      if goal.length > 300 then return ()
      let refs := hs.map fun h =>
        Json.mkObj [("premise", toJson h.2), ("used", toJson (e.containsFVar h.1))]
      let row := Json.mkObj [("name", toJson n.toString), ("direct", toJson e.isFVar),
        ("goal", toJson goal), ("refs", Json.arr refs)]
      IO.println ("STEP " ++ row.compress)

end SmlTrace
