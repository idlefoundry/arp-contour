// The arpeggiator mockup's own pattern functions (docs/mockups/arpeggiator/source.html),
// extracted verbatim and run headless, for daw-patch's parity test (library::contour,
// mockup_parity). Regenerate from the repository root:
//   node crates/daw-patch/tests/fixtures/arpeggiator-mockup.mjs \
//     docs/mockups/arpeggiator/source.html > crates/daw-patch/tests/fixtures/arpeggiator-mockup.json
// `--full` (after the path) gives 3600 cases (three chords, one and two octaves) instead of
// the committed 600; ARP_MOCKUP_CASES=<file> points the test at such a file.
import { readFileSync } from "node:fs";
const html = readFileSync(process.argv[2], "utf8");
const script = html.slice(html.indexOf("<script>") + 8, html.lastIndexOf("</script>"));
function extract(name) {
  const at = script.indexOf(`function ${name}(`);
  if (at < 0) throw new Error(name);
  let i = script.indexOf("{", at), depth = 0;
  for (; i < script.length; i++) { if (script[i] === "{") depth++; else if (script[i] === "}" && --depth === 0) break; }
  return script.slice(at, i + 1);
}
const names = ["curve","shapeValue","total","grid","phase","pitchPool","rankAt","classic","patternOrdinal","rankFor","sourceStep","authoredKind","stepKind","retriggerHeld","applyRepeats","effectiveRank","level","editPitch","velocityCurve","velocityValue","velocityAt","custom"];
const body = names.map(extract).join("\n");
const make = new Function("cfg", `
  const els = {swing:{value:String(cfg.swing)}, octaves:{value:String(cfg.octaves)}, toast:{textContent:''}, contour:{value:''}};
  const $ = id => els[id] ?? {value:'', textContent:''};
  const clamp=(v,a,b)=>Math.max(a,Math.min(b,v));
  let serial=100, mode=cfg.mode, points=cfg.points.map((p,i)=>({id:i+1,x:p[0],y:p[1]})), held=cfg.held.slice(), inverted=cfg.inv, retrograded=cfg.rev;
  let velocityPoints=cfg.vpoints.map((p,i)=>({id:i+1,x:p[0],y:p[1]})), velocityInverted=cfg.vinv, velocityRetrograded=cfg.vrev;
  let algorithm=cfg.algorithm, presetKey='tide', pitchEdits=new Map(cfg.edits), stepCount=cfg.steps, patternAuto=cfg.auto, stepAdvance=cfg.wait?'preserve':'advance';
  let stepStates=new Map(cfg.states);
  let poolKey='',pool=[];
  const save=()=>{}, restart=()=>{}, render=()=>{};
  ${body}
  const out = () => { const n = total(); return { total:n, ranks:[...Array(n).keys()].map(i=>rankFor(i)), eff:[...Array(n).keys()].map(i=>effectiveRank(i)), vel:[...Array(n).keys()].map(i=>velocityAt(i)) }; };
  const before = out();
  let after = null;
  if (cfg.action) { applyRepeats(cfg.action); after = {...out(), states:[...stepStates].sort((a,b)=>a[0]-b[0]), edits:[...pitchEdits].sort((a,b)=>a[0]-b[0]), points: points.map(p=>[p.x,p.y])}; }
  return {before, after};
`);
const algs = ["up","down","bounce","converge","diverge","low","random"];
const rustShape = {up:"up",down:"down",bounce:"up_down",converge:"converge",diverge:"diverge",low:"low_up",random:"random_once"};
const tide=[[0,.08],[.17,.34],[.29,.12],[.52,.92],[.68,.57],[.82,.78],[1,.16]];
const cases=[];
const full = process.argv[3] === "--full";
const held = full ? [[48,52,55,59],[60,64,67],[50]] : [[48,52,55,59]];
for (const h of held) for (const oct of (full ? [1,2] : [2])) for (const wait of [false,true]) for (const rev of [false,true]) for (const inv of [false,true]) {
  for (const a of [...algs, "drawn"]) for (const auto of (a==="drawn"?[false]:[true,false])) {
    const cfg = {mode: a==="drawn"?"shape":"pattern", algorithm: a==="drawn"?"up":a, shape: a==="drawn"?"drawn":rustShape[a], held:h, octaves:oct, wait, rev, inv, auto, steps: 11, swing: 0,
      points: tide, vpoints: [[0,1],[.4,.3],[1,.7]], vinv: inv, vrev: rev, edits: a==="drawn"?[]:[[2,0.9],[7,0.1]], states: [[1,"rest"],[4,"tie"],[5,"tie"],[9,"rest"]], action: null};
    cases.push(cfg);
    for (const action of ["retrigger","hold","mute","reset"]) cases.push({...cfg, action});
  }
}
const results = cases.map(c => { try { return {cfg:c, ...make(c)}; } catch (e) { return {cfg:c, error:String(e)}; } });
process.stdout.write("[\n" + results.map(r => JSON.stringify(r)).join(",\n") + "\n]\n");
