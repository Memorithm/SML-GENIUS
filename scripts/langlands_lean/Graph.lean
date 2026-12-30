import Lean

open Lean Meta

/- External oracle. The ordered expression DAG uses de Bruijn indices with
   explicit binder domains. Proofs and types share nodes in one declaration.
   Constant signatures are retained for direct references, without unfolding. -/
namespace SmlTrace
structure Graph where
  seen : Std.HashMap Expr Nat := {}
  nodes : Array Json := #[]

private def tag (s : String) (xs : Array Json) := Json.arr (#[toJson s] ++ xs)

private partial def visit (e : Expr) : StateM Graph Nat := do
  if let some i := (← get).seen[e]? then return i
  let node ← match e with
  | .app f x => do pure (tag "app" #[toJson (← visit f), toJson (← visit x)])
  | .forallE n t b bi => do
      pure (tag "forall" #[toJson n.toString, toJson (reprStr bi), toJson (← visit t), toJson (← visit b)])
  | .lam n t b bi => do
      pure (tag "lam" #[toJson n.toString, toJson (reprStr bi), toJson (← visit t), toJson (← visit b)])
  | .letE n t v b d => do
      pure (tag "let" #[toJson n.toString, toJson (← visit t), toJson (← visit v), toJson (← visit b), toJson d])
  | .const n us => pure (tag "const" #[toJson n.toString, toJson (us.map toString)])
  | .sort u => pure (tag "sort" #[toJson (toString u)])
  | .proj n i x => do pure (tag "proj" #[toJson n.toString, toJson i, toJson (← visit x)])
  | .bvar i => pure (tag "bvar" #[toJson i])
  | .lit (.natVal n) => pure (tag "nat" #[toJson (toString n)])
  | .lit (.strVal s) => pure (tag "str" #[toJson s])
  | .mdata _ x => do return ← visit x
  | .mvar _ | .fvar _ => panic! "expected closed kernel term"
  let i := (← get).nodes.size
  modify fun s => { seen := s.seen.insert e i, nodes := s.nodes.push node }
  return i

private def role : ConstantInfo → String
  | .thmInfo _ => "lemma"
  | .defnInfo _ => "definition"
  | .axiomInfo _ => "axiom"
  | .ctorInfo _ => "constructor"
  | .recInfo _ => "recursor"
  | .opaqueInfo _ => "opaque"
  | .inductInfo _ => "inductive"
  | .quotInfo _ => "quotient"

def emit (n : Name) : MetaM Unit := do
  let env ← getEnv
  let some (.thmInfo info) := env.find? n | throwError "expected theorem {n}"
  let axioms ← collectAxioms n
  for a in axioms do
    unless #[``propext, ``Quot.sound, ``Classical.choice].contains a do
      throwError "refused axiom {a}"
  let t := info.type
  let p := info.value
  if t.hasMVar || p.hasMVar || p.hasLooseBVars || t.hasLooseBVars then
    throwError "open declaration"
  let (ti, g) := (visit t).run {}
  let (pi, g) := (visit p).run g
  let mut graph := g
  let mut deps := #[]
  let tc := t.getUsedConstants
  let pc := p.getUsedConstants
  for c in (tc ++ pc).toList.eraseDups do
    let some ci := env.find? c | throwError "missing dependency {c}"
    let (di, g') := (visit ci.type).run graph
    graph := g'
    deps := deps.push <| Json.mkObj [("name", toJson c.toString), ("role", toJson (role ci)),
      ("inType", toJson (tc.contains c)), ("inProof", toJson (pc.contains c)), ("type", toJson di)]
  let args ← forallTelescope t fun xs goal => do
    let mut items := #[]
    let mut body := p
    for x in xs do
      let tx ← inferType x
      let v ← x.fvarId!.getDecl
      let mut used := Json.null
      if body.isLambda then
        body := body.bindingBody!.instantiate1 x
        used := toJson (body.containsFVar x.fvarId!)
      items := items.push <| Json.mkObj [("name", toJson v.userName.toString),
        ("role", toJson (if ← isProp tx then "hypothesis" else "parameter")),
        ("type", toJson (toString (← ppExpr tx))), ("occurs", used)]
    return Json.mkObj [("args", Json.arr items), ("goal", toJson (toString (← ppExpr goal)))]
  let obj := Json.mkObj [("name", toJson n.toString), ("binders", args),
    ("universes", toJson (info.levelParams.map toString)),
    ("type", toJson ti), ("proof", toJson pi), ("nodes", Json.arr graph.nodes),
    ("refs", Json.arr deps), ("axioms", toJson (axioms.map toString))]
  IO.println ("LC03 " ++ obj.compress)

end SmlTrace
