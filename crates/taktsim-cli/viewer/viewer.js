var e=`precision highp float;
`,i=Math.SQRT1_2,a=.40824829,o=.81649658,t=`const float SIDE = ${i.toFixed(8)}, DOWN = ${a.toFixed(8)}, UP = ${o.toFixed(8)};
`,n=`${e}${t}
in vec3 corner;
in float face;       // 0 top, 1 front, 2 side
in vec4 origin;      // x, y, z, kind
in vec3 size;
in vec4 edge, light;
uniform vec4 camera; // middle of the picture, and its scale
out vec2 onFace, onFloor;
flat out vec2 faceSize, kind;
flat out vec4 edgeColour, lightColour;
void main() {
  vec3 q = corner * size;
  faceSize = face < .5 ? size.xz : face < 1.5 ? size.xy : size.zy;
  onFace = face < .5 ? q.xz : face < 1.5 ? q.xy : q.zy;
  onFace += face < .5 ? faceSize * .5 : vec2(faceSize.x * .5, 0.);
  edgeColour = edge;
  lightColour = light;
  kind = vec2(face, origin.w);
  vec3 w = q + origin.xyz;
  onFloor = w.xz;
  gl_Position = vec4(((w.x - w.z) * SIDE - camera.x) * camera.z,
                     (w.y * UP - (w.x + w.z) * DOWN - camera.y) * camera.w,
                     -(w.x + w.y + w.z) / depthRange, 1.);
}`,r=`${e}
in vec2 onFace, onFloor;
flat in vec2 faceSize, kind;
flat in vec4 edgeColour, lightColour;
uniform vec3 top, front, side;
uniform float hairline, glowPass;
out vec4 colour;
void main() {
  float allFaces = step(9.5, kind.y), pattern = kind.y - allFaces * 10., mask = 1.;
  if (pattern > 1.5 && pattern < 2.5) {
    mask = smoothstep(.42, .5, abs(fract((onFloor.x + onFloor.y) * 1.7) - .5) * 2.);
  } else if (pattern > 2.5 && pattern < 3.5) {
    vec2 h = abs(fract(onFloor * 2.6) - .5);
    mask = 1. - smoothstep(.2, .27, max(h.x, h.y));
  } else if (pattern > 5.5) {
    mask = 1. - smoothstep(.44, .56, fract(onFace.y / faceSize.y * 2.5 + .001));
  } else if (pattern > 4.5) {
    vec2 u = min(onFace, faceSize - onFace);
    mask = 1. - smoothstep(.2, .26, min(u.x, u.y));
  } else if (pattern > 3.5) {
    vec2 u = onFace / faceSize;
    mask = smoothstep(.07, .1, min(abs(u.x - u.y), abs(u.x + u.y - 1.)));
  }
  float shade = kind.x < .5 ? 1. : allFaces * (kind.x < 1.5 ? .72 : .5);
  float lit = lightColour.a * mask * shade;
  if (glowPass > .5) { colour = vec4(lightColour.rgb * lit * lit, 1.); return; }
  vec3 c = mix(kind.x < .5 ? top : kind.x < 1.5 ? front : side, lightColour.rgb, lit);
  vec2 perPixel = max(fwidth(onFace), 1e-5), pixels = faceSize / perPixel;
  vec2 d = min(onFace, faceSize - onFace) / perPixel;
  float line = (1. - smoothstep(hairline - .5, hairline + .5, min(d.x, d.y))) * smoothstep(1.5, 5., min(pixels.x, pixels.y));
  colour = vec4(mix(c, edgeColour.rgb, line * edgeColour.a), 1.);
}`,s=`${e}${t}
in vec3 corner, normal;
in vec4 inside;      // how far from up to four edges, as a part of the farthest corner
in vec4 look;        // tone, share of the light, what the light follows, and 1 for glass or 2 for mesh
in vec3 moves;       // the motions that it follows, one after the other, or -1
in vec4 origin;      // x, y, z, and how far it has risen
in vec4 edge, light;
#ifdef STATION
in vec4 out1, out2;  // how far out each motion is
in vec4 glow1, glow2; // how bright what shines with each motion is
in vec4 state;       // the light of a signal lamp
uniform float kinds[8];
uniform vec4 ways[8];
#endif
uniform vec4 camera;
out vec3 facing, onPart;
out vec4 toEdge;
flat out vec3 tone;
flat out vec4 edgeColour, lightColour;
vec3 turned(vec3 p, float axis, float angle) {
  float c = cos(angle), s = sin(angle);
  if (axis < 1.5) return vec3(p.x, p.y * c + p.z * s, p.z * c - p.y * s);
  if (axis < 2.5) return vec3(p.x * c + p.y * s, p.y * c - p.x * s, p.z);
  return vec3(p.x * c - p.z * s, p.y, p.z * c + p.x * s);
}
void main() {
  vec3 p = corner;
  facing = normal;
  onPart = corner;
  toEdge = inside;
  tone = look.xyw;
  edgeColour = edge;
  lightColour = light;
#ifdef STATION
  for (int joint = 0; joint < 3; joint++) {
    int i = int(moves[joint]);
    if (i < 0) break;
    float far = i < 4 ? out1[i] : out2[i - 4], kind = kinds[i];
    vec4 way = ways[i];
    if (kind < .5) p += way.xyz * far;
    else if (kind > 3.5) p = way.xyz + (p - way.xyz) * mix(way.w, 1., far);
    else {
      p = way.xyz + turned(p - way.xyz, kind, way.w * far);
      facing = turned(facing, kind, way.w * far);
    }
  }
  int follows = int(look.z);
  if (follows >= 0) lightColour.a = follows < 4 ? glow1[follows] : glow2[follows - 4];
  else if (follows == -2) lightColour = state;
#endif
  vec3 w = vec3(p.x, p.y * origin.w, p.z) + origin.xyz;
  gl_Position = vec4(((w.x - w.z) * SIDE - camera.x) * camera.z,
                     (w.y * UP - (w.x + w.z) * DOWN - camera.y) * camera.w,
                     -(w.x + w.y + w.z) / depthRange, 1.);
}`,c=`${e}
in vec3 facing, onPart;
in vec4 toEdge;
flat in vec3 tone;
flat in vec4 edgeColour, lightColour;
uniform vec3 top, front, side, ink;
uniform float hairline, glowPass;
out vec4 colour;
float drawn(float away) { return 1. - smoothstep(hairline - .5, hairline + .5, away); }
void main() {
  vec4 perPixel = max(fwidth(toEdge), 1e-6), away = toEdge / perPixel;
  vec4 lines = (1. - smoothstep(hairline - .5, hairline + .5, away)) * smoothstep(1.5, 5., 1. / perPixel);
  float line = max(max(lines.x, lines.y), max(lines.z, lines.w)), lit = lightColour.a * tone.y;
  // What looks up, to the front and to the side has the look of a box there, and what is between them one between.
  vec3 m = max(facing, 0.);
  m *= m;
  m /= max(m.x + m.y + m.z, 1e-4);
  // The rim of what is round is where it turns away.
  float turn = dot(facing, vec3(.57735027)), each = max(fwidth(turn), 1e-6);
  float rim = drawn(turn / each) * smoothstep(1.5, 5., 15. / each);
  vec2 on = m.y > .5 ? onPart.xz : m.z > .5 ? onPart.xy : onPart.zy, across = max(fwidth(on), 1e-6);
  if (tone.z > .5) {
    // One looks through glass and mesh: nothing is drawn but their edges and a few lines on them.
    float within;
    if (tone.z < 1.5) {
      float slant = (on.x + on.y) * .6, wide = max(fwidth(slant), 1e-6), at = fract(slant);
      // From so far away that the two would run together, there are none.
      within = drawn(min(abs(at - .42), abs(at - .5)) / wide) * .4 * smoothstep(1.5, 3.5, .08 / wide);
    } else {
      // Its wires are never nearer to each other than a few pixels.
      vec2 pitch = .16 * exp2(ceil(max(log2(across * 5. / .16), 0.)));
      vec2 wire = (.5 - abs(fract(on / pitch) - .5)) * pitch / across;
      within = drawn(min(wire.x, wire.y)) * .5;
    }
    float all = max(max(line, rim), within);
    if (all < .2) discard;
    vec3 seen = mix(mix(front, edgeColour.rgb, all * edgeColour.a), lightColour.rgb, lit * all);
    colour = glowPass > .5 ? vec4(lightColour.rgb * lit * lit * all, 1.) : vec4(seen, 1.);
    return;
  }
  lit *= dot(m, vec3(.5, 1., .72));
  if (glowPass > .5) { colour = vec4(lightColour.rgb * lit * lit, 1.); return; }
  vec3 c = mix(m.x * side + m.y * top + m.z * front, ink, tone.x * dot(m, vec3(.55, 1., .75)));
  c = mix(c, lightColour.rgb, lit);
  colour = vec4(mix(c, edgeColour.rgb, max(line, rim) * edgeColour.a), 1.);
}`,l=`${e}
flat in vec4 lightColour;
uniform float glowPass;
out vec4 colour;
void main() { colour = vec4(lightColour.rgb * lightColour.a * (glowPass > .5 ? .6 : 1.), 1.); }`,u=`${e}${t}
in vec2 corner;
uniform vec4 camera;
out vec2 world;
void main() {
  vec2 s = corner / camera.zw + camera.xy;
  float a = s.x / SIDE, b = -s.y / DOWN;
  world = vec2(a + b, b - a) * .5;
  gl_Position = vec4(corner, 0., 1.);
}`,d=`${e}const float STEP = 0.56;
in vec2 world;
uniform sampler2D floorLight;
uniform vec3 ground, ink, acid;
uniform vec4 lightMap;  // where the light on the floor begins, and its size
uniform vec4 middle;    // of the line, and its size
uniform vec4 selected;  // the ring around what is selected: middle and half size
uniform vec3 options;   // faint light of the floor, strength of the ring, outline of the ring
out vec4 colour;
void main() {
  vec2 g = world / STEP, id = floor(g) + .5, f = abs(fract(g) - .5), w = fwidth(g);
  float inside = (1. - smoothstep(.42 - w.x, .42 + w.x, f.x)) * (1. - smoothstep(.42 - w.y, .42 + w.y, f.y));
  inside = mix(inside, .7, smoothstep(.2, .45, max(w.x, w.y)));
  vec2 c = id * STEP, q = (c - middle.xy) / middle.zw, u = (c - lightMap.xy) / lightMap.zw;
  float base = options.x * exp(-dot(q, q));
  vec4 l = all(greaterThan(u, vec2(0.))) && all(lessThan(u, vec2(1.))) ? texture(floorLight, u) : vec4(0.);
  float a = l.a + base;
  vec3 lit = (l.rgb + ink * base) / max(a, 1e-4), r = mix(ground, lit, min(a, .85) * inside);
  vec2 s = abs(c - selected.xy) - selected.zw;
  float ring = max(s.x, s.y);
  if (options.y > 0. && ring < 0. && ring > -STEP) {
    r = mix(r, acid, inside * options.y);
    if (options.z > .5) r = mix(r, ink, step(.33, max(f.x, f.y)) * inside);
  }
  colour = vec4(r, 1.);
}`,f=`${e}
in vec2 corner;
in vec4 origin;  // x, z, reach, radius of the ring of a new breakdown
in vec4 light;
uniform vec4 lightMap;
flat out vec4 lamp, lightColour;
out vec2 away;
void main() {
  lamp = origin;
  lightColour = light;
  away = corner * (origin.w > 0. ? origin.w + 3. : 2.4 * sqrt(origin.z));
  gl_Position = vec4((origin.xy + away - lightMap.xy) / lightMap.zw * 2. - 1., 0., 1.);
}`,p=`${e}
flat in vec4 lamp, lightColour;
in vec2 away;
out vec4 colour;
void main() {
  float r = length(away), a = lightColour.a * exp(-r * r / lamp.z);
  if (lamp.w > 0.) a += max(0., 1. - lamp.w / 16.) * .8 * exp(-pow(r - lamp.w, 2.) * 1.6);
  colour = vec4(lightColour.rgb * a, a);
}`,m=`${e}
in vec2 corner;
out vec2 uv;
void main() { uv = corner * .5 + .5; gl_Position = vec4(corner, 0., 1.); }`,h=`${e}
in vec2 uv;
uniform sampler2D first, second;
uniform vec2 pixel;
out vec4 colour;
vec4 near(vec2 d) { return texture(first, uv + d * pixel); }
`,g=`${h}
void main() {
  colour = (near(vec2(0.)) * 4. + near(vec2(1., 1.)) + near(vec2(-1., -1.)) + near(vec2(1., -1.)) + near(vec2(-1., 1.))) / 8.;
}`,_=`${h}
void main() {
  vec4 wide = near(vec2(-2., 0.)) + near(vec2(2., 0.)) + near(vec2(0., 2.)) + near(vec2(0., -2.));
  vec4 close = near(vec2(1., 1.)) + near(vec2(-1., 1.)) + near(vec2(1., -1.)) + near(vec2(-1., -1.));
  colour = .62 * (wide + 2. * close) / 12. + .5 * texture(second, uv);
}`,v=`${h}
void main() { colour = vec4(texture(first, uv).rgb * .62 + texture(second, uv).rgb * .12, 0.); }`,y={vertex:n,fragment:r},b={vertex:s,fragment:c},x={vertex:n,fragment:l},S={vertex:u,fragment:d},C={vertex:f,fragment:p},w={vertex:m,fragment:g},T={vertex:m,fragment:_},E={vertex:m,fragment:v},D=(e,t,n=0)=>[(e-t)*i,n*o-(e+t)*a];function O(e,t){let n=e/i,r=-t/a;return[(n+r)/2,(r-n)/2]}function k(e,t,n,r,i=0){let[a,o]=D(n,r,i),[s,c]=D(e.x,e.z);return[t.width/2+(a-s)*e.zoom,t.height/2-(o-c)*e.zoom]}function A(e,t,n,r){let[i,a]=D(e.x,e.z);return O(i+(n-t.width/2)/e.zoom,a-(r-t.height/2)/e.zoom)}var j=.2;function M(e,t,n,r,i){let a=Math.min(160,Math.max(j,e.zoom*i)),[o,s]=D(e.x,e.z),c=1/e.zoom-1/a;[e.x,e.z]=O(o+(n-t.width/2)*c,s-(r-t.height/2)*c),e.zoom=a}var N=600,ee=[.5,.95,.99];function P(e){let t=[...e].sort((e,t)=>e-t),n=t.length-1;return ee.map(e=>(t[Math.min(n,Math.floor(e*t.length))]??0).toFixed(1)).join(` / `)}var te=class{#e=[];#t=0;#n={passed:0,script:0};#r=0;add(e){let t=this.#r;this.#r=e.script,e.passed>500?(this.#t++,e.passed>this.#n.passed&&(this.#n={passed:e.passed,script:t})):(this.#e.push(e),this.#e.length>N&&this.#e.shift())}lines(e,t,n){let{passed:r,script:i}=this.#n,a=this.#e.flatMap(({chip:e})=>e===null?[]:[e]),o=this.#e.map(e=>e.passed),s=o.reduce((e,t)=>e+t,0),c=(a.reduce((e,t)=>e+t,0)/a.length/s*o.length*100).toFixed(0);return[`${String(o.length)} pictures, ms: p50 / p95 / p99`,...this.#t>0?[`${String(this.#t)} gaps over 500 ms, longest ${r.toFixed(0)}, script ${i.toFixed(1)}`]:[],`between pictures  ${P(o)}`,`script            ${P(this.#e.map(e=>e.script))}`,a.length===0?`graphics chip     not told by this browser`:`graphics chip     ${P(a)}, busy ${c} %`,`${String(Math.round(n.width))} x ${String(Math.round(n.height))} points at ${t.ratio.toFixed(2)}, halo ${t.halo?`on`:`off`}`,`${String(e.calls)} calls, ${String(e.boxes)} boxes, ${(e.bytes/1024).toFixed(0)} KiB, ${(e.pixels.reduce((e,t)=>e+t,0)/1e6).toFixed(1)} M pixels`]}},F={p95:17,p99:25,long:50,jump:200,click:100,reload:1e3},ne=28800,re=100,ie=500,I=.85,L=(e,t)=>e.toSorted((e,t)=>e-t)[Math.min(e.length-1,Math.floor(t*e.length))]??1/0,ae=e=>e.reduce((e,t)=>Math.max(e,t),0),oe=e=>e.toFixed(0);function se(e,t){let[n,r]=[D(e.x,e.z),D(t.x,t.z)];return{right:(n[0]-r[0])*e.zoom,down:(r[1]-n[1])*e.zoom,larger:t.zoom/e.zoom}}function ce(e,t,n){let{right:r,down:i,larger:a}=se(e,t);return Math.max(Math.abs(r),Math.abs(i),Math.abs(a-1)*n)<.1}var le=async e=>new Promise(t=>{setTimeout(t,e)}),ue=async()=>new Promise(e=>{requestAnimationFrame(()=>{let{port1:t,port2:n}=new MessageChannel;t.addEventListener(`message`,()=>{t.close(),e()}),t.start(),n.postMessage(null)})}),de=e=>document.getElementById(e),fe=(e,t={})=>{document.body.dispatchEvent(new KeyboardEvent(`keydown`,{key:e,bubbles:!0,cancelable:!0,...t}))},pe=(e,t,n,r)=>{let{left:i,top:a}=e.getBoundingClientRect();e.dispatchEvent(new PointerEvent(t,{pointerId:99,clientX:i+n,clientY:a+r,bubbles:!0}))},me=(e,t)=>{let{left:n,top:r,width:i,height:a}=e.getBoundingClientRect(),o={clientX:n+i/2,clientY:r+a/2};e.dispatchEvent(new WheelEvent(`wheel`,{deltaY:t,...o,bubbles:!0,cancelable:!0}))},he=e=>Number(/\d{13}$/.exec(e)?.[0]??NaN),ge=class{#e;#t=de(`stage`);#n=de(`time`);#r=[];#i=[];#a=null;#o=!1;#s;constructor(e,t){this.#e=e,this.#s=t}add(e){this.#r.push(e),this.#a=this.#e.lowered??this.#a}async run(e){let[t,n]=[this.#t,this.#n],r=()=>{this.#o=!0};t.setPointerCapture=()=>void 0,n.setPointerCapture=()=>void 0,document.addEventListener(`visibilitychange`,r),this.#o=document.hidden;let i=this.#l();try{return await this.#c(e)}finally{i(),document.removeEventListener(`visibilitychange`,r);for(let e of[`pointerup`,`pointercancel`])pe(t,e,0,0),pe(n,e,0,0);Reflect.deleteProperty(t,`setPointerCapture`),Reflect.deleteProperty(n,`setPointerCapture`)}}async#c(e){let t=this.#e,[n,r]=[this.#t,this.#n];for(;!t.whole;)await ue();let i=e=>{let{width:t,height:n}=r.getBoundingClientRect();pe(r,`pointerdown`,t*e,n/2),pe(r,`pointerup`,t*e,n/2)},a=e=>{de(`speeds`).querySelector(`button[value="${String(e)}"]`).click()},{width:o,height:s}=n.getBoundingClientRect(),c=[],l=0,u=()=>{e(l++,8)};u(),this.#f(),fe(`f`),a(60),i(I),t.playing||de(`play`).click(),await le(1500);let d=t.units;c.push(await this.#u(`play 60x`,5e3)),u(),i(.3),a(3600),c.push(await this.#u(`play 3600x`,3e3)),a(60),i(I),u();let f=e=>e/2e3*2*Math.PI;this.#f(),pe(n,`pointerdown`,o/2,s/2),c.push(await this.#u(`drag`,4e3,e=>{pe(n,`pointermove`,o*(.5+.2*Math.sin(f(e))),s*(.7-.2*Math.cos(f(e))))})),pe(n,`pointerup`,o/2,s/2),u(),c.push(await this.#u(`zoom`,4e3,e=>{me(n,e%2e3<1e3?-40:40)})),fe(`f`),u();let p=r.getBoundingClientRect();pe(r,`pointerdown`,p.width/2,p.height/2),c.push(await this.#u(`scrub`,4e3,e=>{pe(r,`pointermove`,p.width*(.5-.45*Math.sin(f(e))),p.height/2)})),pe(r,`pointerup`,p.width/2,p.height/2),u();let m=[];for(let e=1;e<=24;e++)m.push(await this.#d(e,()=>{i(e*.618%1)}));i(I),u();let h=await this.#_(),g=await this.#m()&&await this.#h();u(),i(I);let _=this.#s?await this.#v():null;return{machine:[`${new Date().toISOString().slice(0,16)}Z, ${navigator.userAgent}`,`${function(){let e=de(`drawing`).getContext(`webgl2`),t=e?.getExtension(`WEBGL_debug_renderer_info`);return t==null?`graphics chip not named`:String(e.getParameter(t.UNMASKED_RENDERER_WEBGL))}()}, ${String(navigator.hardwareConcurrency)} threads`,`${t.drawing}, ${String(t.stations)} stations, ${String(d)} units`],phases:c,jumps:m,clicks:h,nextPicture:g,reloads:_,hidden:this.#o}}#l(){if(PerformanceObserver.supportedEntryTypes.includes(`longtask`)){let e=new PerformanceObserver(e=>{for(let{startTime:t,duration:n}of e.getEntries())this.#i.push({from:t,took:n})});return e.observe({type:`longtask`}),()=>{e.disconnect()}}let e=performance.now(),t=setInterval(()=>{let t=performance.now();t-e>F.long&&this.#i.push({from:e,took:t-e}),e=t},4);return()=>{clearInterval(t)}}async#u(e,t,n=()=>void 0){await le(400),this.#r=[],this.#a=this.#e.lowered;let r=performance.now();for(let e=0;e<t;e=performance.now()-r)n(e),await ue();let i=performance.now(),[a,o]=[this.#r,this.#a];return await le(200),{name:e,pictures:a,long:this.#i.filter(e=>e.from>=r&&e.from<i).map(({took:e})=>e),lowered:o}}async#d(e,t){await le(250+e*7%17);let n=performance.now(),r=t();do await ue();while(!this.#e.there&&performance.now()-n<5e3);return r===!1?1/0:performance.now()-n}#f(){for(let e=0;e<3&&(this.#e.selected>=0||document.body.classList.contains(`presenting`));e++)fe(`Escape`)}async#p(){let{width:e}=this.#t.getBoundingClientRect(),t=performance.now();do await ue();while(!ce(this.#e.camera,this.#e.goal,e)&&performance.now()-t<5e3);return this.#e.camera}async#m(){this.#f();let e=await this.#p();pe(this.#t,`pointerdown`,40,40),pe(this.#t,`pointermove`,100,70),await ue();let{right:t,down:n}=se(e,this.#e.camera);return pe(this.#t,`pointerup`,100,70),Math.abs(t-60)<1&&Math.abs(n-30)<1}async#h(){let e=await this.#p(),{width:t}=this.#t.getBoundingClientRect();return me(this.#t,-100),await ue(),(se(e,this.#e.camera).larger-1)*(t/2)>=1}#g(e){let{places:t}=this.#e,n=t[e%t.length];return n!==void 0&&(pe(this.#t,`pointerdown`,n.x,n.y),pe(this.#t,`pointerup`,n.x,n.y),this.#e.selected===n.station)}async#_(){let e=(e,t={})=>()=>{de(e).dispatchEvent(new MouseEvent(`click`,{bubbles:!0,...t}))},t=[...[0,1,2,3,4].map(e=>[`station`,()=>this.#g(e)]),[`pause`,e(`play`)],[`next event`,e(`on`)],[`event before`,e(`back`)],[`next stop`,e(`on`,{shiftKey:!0})],[`stop before`,e(`back`,{shiftKey:!0})],[`play`,e(`play`)],[`theme`,e(`theme`)],[`theme`,e(`theme`)],[`language`,e(`language`)],[`language`,e(`language`)],[`present`,e(`present`)],[`leave`,e(`leave`)]],n=[];for(let[e,[r,i]]of t.entries())n.push({name:r,took:await this.#d(e,i)});return n}async#v(){this.#e.playing||de(`play`).click();for(let e=0;e<5&&!this.#g(e);e++);await this.#p(),fe(`ArrowRight`,{ctrlKey:!0});let e=[],t=this.#e;for(;e.length<3;){let{name:n,goal:r,time:i}=t,a=performance.now();for(;t.name===n&&performance.now()-a<2e4;)await ue();let o=he(t.name);if(t.name===n||Number.isNaN(o))break;let s=Date.now()-o;for(;!t.there&&Date.now()-o<1e4;)await ue();let{x:c,z:l,zoom:u}=t.goal,d=t.horizon<=ne&&t.stations<re,f=c===r.x&&l===r.z&&u===r.zoom&&t.time>=i;e.push({shown:s,moment:Date.now()-o,together:d,kept:f})}return e}},_e=1e3,ve=1001,ye=1002,be=1003,xe=1004,R=1005,Se=1006,Ce=1007,we=1008,Te=1009,Ee=1010,et=1011,tt=1012,z=1013,nt=1014,rt=1015,it=1016,at=1017,ot=1018,st=1020,B=35902,V=35899,ct=1021,lt=1022,ut=1023,dt=1026,ft=1027,pt=1028,mt=1029,ht=1030,gt=1031,_t=1033,vt=33776,yt=33777,bt=33778,xt=33779,St=35840,Ct=35841,wt=35842,Tt=35843,Et=36196,en=37492,tn=37496,nn=37488,rn=37489,an=37490,on=37491,sn=37808,cn=37809,ln=37810,un=37811,dn=37812,fn=37813,pn=37814,mn=37815,hn=37816,gn=37817,_n=37818,vn=37819,yn=37820,bn=37821,xn=36492,Sn=36494,Cn=36495,wn=36283,Tn=36284,En=36285,er=36286,tr=2300,nr=2301,rr=2302,ir=2303,ar=2400,or=2401,sr=2402,cr=3200,lr=`srgb`,ur=`srgb-linear`,dr=`linear`,fr=`srgb`,pr=7680,mr=35044,hr=35048,gr=`300 es`,_r=2e3;
/**
* @license
* Copyright 2010-2026 Three.js Authors
* SPDX-License-Identifier: MIT
*/
function vr(e){return document.createElementNS(`http://www.w3.org/1999/xhtml`,e)}var yr={};function br(...e){let t=`THREE.`+e.shift();console.log(t,...e)}function xr(e){let t=e[0];if(typeof t==`string`&&t.startsWith(`TSL:`)){let t=e[1];t&&t.isStackTrace?e[0]+=` `+t.getLocation():e[1]=`Stack trace not available. Enable "THREE.Node.captureStackTrace" to capture stack traces.`}return e}function H(...e){e=xr(e);let t=`THREE.`+e.shift();{let n=e[0];n&&n.isStackTrace?console.warn(n.getError(t)):console.warn(t,...e)}}function U(...e){e=xr(e);let t=`THREE.`+e.shift();{let n=e[0];n&&n.isStackTrace?console.error(n.getError(t)):console.error(t,...e)}}function Sr(...e){let t=e.join(` `);t in yr||(yr[t]=!0,H(...e))}var Cr={0:0,2:6,4:4,3:5,1:1,6:2,7:7,5:3},wr=class{addEventListener(e,t){this._listeners===void 0&&(this._listeners={});let n=this._listeners;n[e]===void 0&&(n[e]=[]),n[e].indexOf(t)===-1&&n[e].push(t)}hasEventListener(e,t){let n=this._listeners;return n!==void 0&&n[e]!==void 0&&n[e].indexOf(t)!==-1}removeEventListener(e,t){let n=this._listeners;if(n===void 0)return;let r=n[e];if(r!==void 0){let e=r.indexOf(t);e!==-1&&r.splice(e,1)}}dispatchEvent(e){let t=this._listeners;if(t===void 0)return;let n=t[e.type];if(n!==void 0){e.target=this;let t=n.slice(0);for(let n=0,r=t.length;n<r;n++)t[n].call(this,e);e.target=null}}},Tr=`00.01.02.03.04.05.06.07.08.09.0a.0b.0c.0d.0e.0f.10.11.12.13.14.15.16.17.18.19.1a.1b.1c.1d.1e.1f.20.21.22.23.24.25.26.27.28.29.2a.2b.2c.2d.2e.2f.30.31.32.33.34.35.36.37.38.39.3a.3b.3c.3d.3e.3f.40.41.42.43.44.45.46.47.48.49.4a.4b.4c.4d.4e.4f.50.51.52.53.54.55.56.57.58.59.5a.5b.5c.5d.5e.5f.60.61.62.63.64.65.66.67.68.69.6a.6b.6c.6d.6e.6f.70.71.72.73.74.75.76.77.78.79.7a.7b.7c.7d.7e.7f.80.81.82.83.84.85.86.87.88.89.8a.8b.8c.8d.8e.8f.90.91.92.93.94.95.96.97.98.99.9a.9b.9c.9d.9e.9f.a0.a1.a2.a3.a4.a5.a6.a7.a8.a9.aa.ab.ac.ad.ae.af.b0.b1.b2.b3.b4.b5.b6.b7.b8.b9.ba.bb.bc.bd.be.bf.c0.c1.c2.c3.c4.c5.c6.c7.c8.c9.ca.cb.cc.cd.ce.cf.d0.d1.d2.d3.d4.d5.d6.d7.d8.d9.da.db.dc.dd.de.df.e0.e1.e2.e3.e4.e5.e6.e7.e8.e9.ea.eb.ec.ed.ee.ef.f0.f1.f2.f3.f4.f5.f6.f7.f8.f9.fa.fb.fc.fd.fe.ff`.split(`.`),Er=Math.PI/180,ei=180/Math.PI;function ti(){let e=Math.random()*0xffffffff|0,t=Math.random()*0xffffffff|0,n=Math.random()*0xffffffff|0,r=Math.random()*0xffffffff|0;return(Tr[e&255]+Tr[e>>8&255]+Tr[e>>16&255]+Tr[e>>24&255]+`-`+Tr[t&255]+Tr[t>>8&255]+`-`+Tr[t>>16&15|64]+Tr[t>>24&255]+`-`+Tr[n&63|128]+Tr[n>>8&255]+`-`+Tr[n>>16&255]+Tr[n>>24&255]+Tr[r&255]+Tr[r>>8&255]+Tr[r>>16&255]+Tr[r>>24&255]).toLowerCase()}function W(e,t,n){return Math.max(t,Math.min(n,e))}function ni(e,t,n){return(1-n)*e+n*t}function ri(e){return 2**Math.floor(Math.log2(e))}function ii(e){switch(e.constructor){case Uint32Array:return 0xffffffff;case Uint16Array:return 65535;case Uint8Array:case Uint8ClampedArray:return 255;case Int32Array:return 0x7fffffff;case Int16Array:return 32767;case Int8Array:return 127}}var G=class{static{this.prototype.isVector2=!0}constructor(e=0,t=0){this.x=e,this.y=t}get width(){return this.x}set width(e){this.x=e}get height(){return this.y}set height(e){this.y=e}set(e,t){return this.x=e,this.y=t,this}setScalar(e){return this.x=e,this.y=e,this}setX(e){return this.x=e,this}setY(e){return this.y=e,this}setComponent(e,t){switch(e){case 0:this.x=t;break;case 1:this.y=t;break;default:throw Error(`THREE.Vector2: index is out of range: `+e)}return this}getComponent(e){switch(e){case 0:return this.x;case 1:return this.y;default:throw Error(`THREE.Vector2: index is out of range: `+e)}}clone(){return new this.constructor(this.x,this.y)}copy(e){return this.x=e.x,this.y=e.y,this}add(e){return this.x+=e.x,this.y+=e.y,this}addScalar(e){return this.x+=e,this.y+=e,this}addVectors(e,t){return this.x=e.x+t.x,this.y=e.y+t.y,this}addScaledVector(e,t){return this.x+=e.x*t,this.y+=e.y*t,this}sub(e){return this.x-=e.x,this.y-=e.y,this}subScalar(e){return this.x-=e,this.y-=e,this}subVectors(e,t){return this.x=e.x-t.x,this.y=e.y-t.y,this}multiply(e){return this.x*=e.x,this.y*=e.y,this}multiplyScalar(e){return this.x*=e,this.y*=e,this}divide(e){return this.x/=e.x,this.y/=e.y,this}divideScalar(e){return this.multiplyScalar(1/e)}applyMatrix3(e){let t=this.x,n=this.y,r=e.elements;return this.x=r[0]*t+r[3]*n+r[6],this.y=r[1]*t+r[4]*n+r[7],this}min(e){return this.x=Math.min(this.x,e.x),this.y=Math.min(this.y,e.y),this}max(e){return this.x=Math.max(this.x,e.x),this.y=Math.max(this.y,e.y),this}clamp(e,t){return this.x=W(this.x,e.x,t.x),this.y=W(this.y,e.y,t.y),this}clampScalar(e,t){return this.x=W(this.x,e,t),this.y=W(this.y,e,t),this}clampLength(e,t){let n=this.length();return this.divideScalar(n||1).multiplyScalar(W(n,e,t))}floor(){return this.x=Math.floor(this.x),this.y=Math.floor(this.y),this}ceil(){return this.x=Math.ceil(this.x),this.y=Math.ceil(this.y),this}round(){return this.x=Math.round(this.x),this.y=Math.round(this.y),this}roundToZero(){return this.x=Math.trunc(this.x),this.y=Math.trunc(this.y),this}negate(){return this.x=-this.x,this.y=-this.y,this}dot(e){return this.x*e.x+this.y*e.y}cross(e){return this.x*e.y-this.y*e.x}lengthSq(){return this.x*this.x+this.y*this.y}length(){return Math.sqrt(this.x*this.x+this.y*this.y)}manhattanLength(){return Math.abs(this.x)+Math.abs(this.y)}normalize(){return this.divideScalar(this.length()||1)}angle(){return Math.atan2(-this.y,-this.x)+Math.PI}angleTo(e){let t=Math.sqrt(this.lengthSq()*e.lengthSq());if(t===0)return Math.PI/2;let n=this.dot(e)/t;return Math.acos(W(n,-1,1))}distanceTo(e){return Math.sqrt(this.distanceToSquared(e))}distanceToSquared(e){let t=this.x-e.x,n=this.y-e.y;return t*t+n*n}manhattanDistanceTo(e){return Math.abs(this.x-e.x)+Math.abs(this.y-e.y)}setLength(e){return this.normalize().multiplyScalar(e)}lerp(e,t){return this.x+=(e.x-this.x)*t,this.y+=(e.y-this.y)*t,this}lerpVectors(e,t,n){return this.x=e.x+(t.x-e.x)*n,this.y=e.y+(t.y-e.y)*n,this}equals(e){return e.x===this.x&&e.y===this.y}fromArray(e,t=0){return this.x=e[t],this.y=e[t+1],this}toArray(e=[],t=0){return e[t]=this.x,e[t+1]=this.y,e}fromBufferAttribute(e,t){return this.x=e.getX(t),this.y=e.getY(t),this}rotateAround(e,t){let n=Math.cos(t),r=Math.sin(t),i=this.x-e.x,a=this.y-e.y;return this.x=i*n-a*r+e.x,this.y=i*r+a*n+e.y,this}random(){return this.x=Math.random(),this.y=Math.random(),this}*[Symbol.iterator](){yield this.x,yield this.y}},ai=class{constructor(e=0,t=0,n=0,r=1){this.isQuaternion=!0,this._x=e,this._y=t,this._z=n,this._w=r}static slerpFlat(e,t,n,r,i,a,o){let s=n[r+0],c=n[r+1],l=n[r+2],u=n[r+3],d=i[a+0],f=i[a+1],p=i[a+2],m=i[a+3];if(u!==m||s!==d||c!==f||l!==p){let e=s*d+c*f+l*p+u*m;e<0&&(d=-d,f=-f,p=-p,m=-m,e=-e);let t=1-o;if(e<.9995){let n=Math.acos(e),r=Math.sin(n);t=Math.sin(t*n)/r,o=Math.sin(o*n)/r,s=s*t+d*o,c=c*t+f*o,l=l*t+p*o,u=u*t+m*o}else{s=s*t+d*o,c=c*t+f*o,l=l*t+p*o,u=u*t+m*o;let e=1/Math.sqrt(s*s+c*c+l*l+u*u);s*=e,c*=e,l*=e,u*=e}}e[t]=s,e[t+1]=c,e[t+2]=l,e[t+3]=u}static multiplyQuaternionsFlat(e,t,n,r,i,a){let o=n[r],s=n[r+1],c=n[r+2],l=n[r+3],u=i[a],d=i[a+1],f=i[a+2],p=i[a+3];return e[t]=o*p+l*u+s*f-c*d,e[t+1]=s*p+l*d+c*u-o*f,e[t+2]=c*p+l*f+o*d-s*u,e[t+3]=l*p-o*u-s*d-c*f,e}get x(){return this._x}set x(e){this._x=e,this._onChangeCallback()}get y(){return this._y}set y(e){this._y=e,this._onChangeCallback()}get z(){return this._z}set z(e){this._z=e,this._onChangeCallback()}get w(){return this._w}set w(e){this._w=e,this._onChangeCallback()}set(e,t,n,r){return this._x=e,this._y=t,this._z=n,this._w=r,this._onChangeCallback(),this}clone(){return new this.constructor(this._x,this._y,this._z,this._w)}copy(e){return this._x=e.x,this._y=e.y,this._z=e.z,this._w=e.w,this._onChangeCallback(),this}setFromEuler(e,t=!0){let n=e._x,r=e._y,i=e._z,a=e._order,o=Math.cos,s=Math.sin,c=o(n/2),l=o(r/2),u=o(i/2),d=s(n/2),f=s(r/2),p=s(i/2);switch(a){case`XYZ`:this._x=d*l*u+c*f*p,this._y=c*f*u-d*l*p,this._z=c*l*p+d*f*u,this._w=c*l*u-d*f*p;break;case`YXZ`:this._x=d*l*u+c*f*p,this._y=c*f*u-d*l*p,this._z=c*l*p-d*f*u,this._w=c*l*u+d*f*p;break;case`ZXY`:this._x=d*l*u-c*f*p,this._y=c*f*u+d*l*p,this._z=c*l*p+d*f*u,this._w=c*l*u-d*f*p;break;case`ZYX`:this._x=d*l*u-c*f*p,this._y=c*f*u+d*l*p,this._z=c*l*p-d*f*u,this._w=c*l*u+d*f*p;break;case`YZX`:this._x=d*l*u+c*f*p,this._y=c*f*u+d*l*p,this._z=c*l*p-d*f*u,this._w=c*l*u-d*f*p;break;case`XZY`:this._x=d*l*u-c*f*p,this._y=c*f*u-d*l*p,this._z=c*l*p+d*f*u,this._w=c*l*u+d*f*p;break;default:H(`Quaternion: .setFromEuler() encountered an unknown order: `+a)}return t===!0&&this._onChangeCallback(),this}setFromAxisAngle(e,t){let n=t/2,r=Math.sin(n);return this._x=e.x*r,this._y=e.y*r,this._z=e.z*r,this._w=Math.cos(n),this._onChangeCallback(),this}setFromRotationMatrix(e){let t=e.elements,n=t[0],r=t[4],i=t[8],a=t[1],o=t[5],s=t[9],c=t[2],l=t[6],u=t[10],d=n+o+u;if(d>0){let e=.5/Math.sqrt(d+1);this._w=.25/e,this._x=(l-s)*e,this._y=(i-c)*e,this._z=(a-r)*e}else if(n>o&&n>u){let e=2*Math.sqrt(1+n-o-u);this._w=(l-s)/e,this._x=.25*e,this._y=(r+a)/e,this._z=(i+c)/e}else if(o>u){let e=2*Math.sqrt(1+o-n-u);this._w=(i-c)/e,this._x=(r+a)/e,this._y=.25*e,this._z=(s+l)/e}else{let e=2*Math.sqrt(1+u-n-o);this._w=(a-r)/e,this._x=(i+c)/e,this._y=(s+l)/e,this._z=.25*e}return this._onChangeCallback(),this}setFromUnitVectors(e,t){let n=e.dot(t)+1;return n<1e-8?(n=0,Math.abs(e.x)>Math.abs(e.z)?(this._x=-e.y,this._y=e.x,this._z=0):(this._x=0,this._y=-e.z,this._z=e.y)):(this._x=e.y*t.z-e.z*t.y,this._y=e.z*t.x-e.x*t.z,this._z=e.x*t.y-e.y*t.x),this._w=n,this.normalize()}angleTo(e){return 2*Math.acos(Math.abs(W(this.dot(e),-1,1)))}rotateTowards(e,t){let n=this.angleTo(e);if(n===0)return this;let r=Math.min(1,t/n);return this.slerp(e,r),this}identity(){return this.set(0,0,0,1)}invert(){return this.conjugate()}conjugate(){return this._x*=-1,this._y*=-1,this._z*=-1,this._onChangeCallback(),this}dot(e){return this._x*e._x+this._y*e._y+this._z*e._z+this._w*e._w}lengthSq(){return this._x*this._x+this._y*this._y+this._z*this._z+this._w*this._w}length(){return Math.sqrt(this._x*this._x+this._y*this._y+this._z*this._z+this._w*this._w)}normalize(){let e=this.length();return e===0?(this._x=0,this._y=0,this._z=0,this._w=1):(e=1/e,this._x*=e,this._y*=e,this._z*=e,this._w*=e),this._onChangeCallback(),this}multiply(e){return this.multiplyQuaternions(this,e)}premultiply(e){return this.multiplyQuaternions(e,this)}multiplyQuaternions(e,t){let n=e._x,r=e._y,i=e._z,a=e._w,o=t._x,s=t._y,c=t._z,l=t._w;return this._x=n*l+a*o+r*c-i*s,this._y=r*l+a*s+i*o-n*c,this._z=i*l+a*c+n*s-r*o,this._w=a*l-n*o-r*s-i*c,this._onChangeCallback(),this}slerp(e,t){let n=e._x,r=e._y,i=e._z,a=e._w,o=this.dot(e);o<0&&(n=-n,r=-r,i=-i,a=-a,o=-o);let s=1-t;if(o<.9995){let e=Math.acos(o),c=Math.sin(e);s=Math.sin(s*e)/c,t=Math.sin(t*e)/c,this._x=this._x*s+n*t,this._y=this._y*s+r*t,this._z=this._z*s+i*t,this._w=this._w*s+a*t,this._onChangeCallback()}else this._x=this._x*s+n*t,this._y=this._y*s+r*t,this._z=this._z*s+i*t,this._w=this._w*s+a*t,this.normalize();return this}slerpQuaternions(e,t,n){return this.copy(e).slerp(t,n)}random(){let e=2*Math.PI*Math.random(),t=2*Math.PI*Math.random(),n=Math.random(),r=Math.sqrt(1-n),i=Math.sqrt(n);return this.set(r*Math.sin(e),r*Math.cos(e),i*Math.sin(t),i*Math.cos(t))}equals(e){return e._x===this._x&&e._y===this._y&&e._z===this._z&&e._w===this._w}fromArray(e,t=0){return this._x=e[t],this._y=e[t+1],this._z=e[t+2],this._w=e[t+3],this._onChangeCallback(),this}toArray(e=[],t=0){return e[t]=this._x,e[t+1]=this._y,e[t+2]=this._z,e[t+3]=this._w,e}fromBufferAttribute(e,t){return this._x=e.getX(t),this._y=e.getY(t),this._z=e.getZ(t),this._w=e.getW(t),this._onChangeCallback(),this}toJSON(){return this.toArray()}_onChange(e){return this._onChangeCallback=e,this}_onChangeCallback(){}*[Symbol.iterator](){yield this._x,yield this._y,yield this._z,yield this._w}},K=class{static{this.prototype.isVector3=!0}constructor(e=0,t=0,n=0){this.x=e,this.y=t,this.z=n}set(e,t,n){return n===void 0&&(n=this.z),this.x=e,this.y=t,this.z=n,this}setScalar(e){return this.x=e,this.y=e,this.z=e,this}setX(e){return this.x=e,this}setY(e){return this.y=e,this}setZ(e){return this.z=e,this}setComponent(e,t){switch(e){case 0:this.x=t;break;case 1:this.y=t;break;case 2:this.z=t;break;default:throw Error(`THREE.Vector3: index is out of range: `+e)}return this}getComponent(e){switch(e){case 0:return this.x;case 1:return this.y;case 2:return this.z;default:throw Error(`THREE.Vector3: index is out of range: `+e)}}clone(){return new this.constructor(this.x,this.y,this.z)}copy(e){return this.x=e.x,this.y=e.y,this.z=e.z,this}add(e){return this.x+=e.x,this.y+=e.y,this.z+=e.z,this}addScalar(e){return this.x+=e,this.y+=e,this.z+=e,this}addVectors(e,t){return this.x=e.x+t.x,this.y=e.y+t.y,this.z=e.z+t.z,this}addScaledVector(e,t){return this.x+=e.x*t,this.y+=e.y*t,this.z+=e.z*t,this}sub(e){return this.x-=e.x,this.y-=e.y,this.z-=e.z,this}subScalar(e){return this.x-=e,this.y-=e,this.z-=e,this}subVectors(e,t){return this.x=e.x-t.x,this.y=e.y-t.y,this.z=e.z-t.z,this}multiply(e){return this.x*=e.x,this.y*=e.y,this.z*=e.z,this}multiplyScalar(e){return this.x*=e,this.y*=e,this.z*=e,this}multiplyVectors(e,t){return this.x=e.x*t.x,this.y=e.y*t.y,this.z=e.z*t.z,this}applyEuler(e){return this.applyQuaternion(si.setFromEuler(e))}applyAxisAngle(e,t){return this.applyQuaternion(si.setFromAxisAngle(e,t))}applyMatrix3(e){let t=this.x,n=this.y,r=this.z,i=e.elements;return this.x=i[0]*t+i[3]*n+i[6]*r,this.y=i[1]*t+i[4]*n+i[7]*r,this.z=i[2]*t+i[5]*n+i[8]*r,this}applyNormalMatrix(e){return this.applyMatrix3(e).normalize()}applyMatrix4(e){let t=this.x,n=this.y,r=this.z,i=e.elements,a=1/(i[3]*t+i[7]*n+i[11]*r+i[15]);return this.x=(i[0]*t+i[4]*n+i[8]*r+i[12])*a,this.y=(i[1]*t+i[5]*n+i[9]*r+i[13])*a,this.z=(i[2]*t+i[6]*n+i[10]*r+i[14])*a,this}applyQuaternion(e){let t=this.x,n=this.y,r=this.z,i=e.x,a=e.y,o=e.z,s=e.w,c=2*(a*r-o*n),l=2*(o*t-i*r),u=2*(i*n-a*t);return this.x=t+s*c+a*u-o*l,this.y=n+s*l+o*c-i*u,this.z=r+s*u+i*l-a*c,this}project(e){return this.applyMatrix4(e.matrixWorldInverse).applyMatrix4(e.projectionMatrix)}unproject(e){return this.applyMatrix4(e.projectionMatrixInverse).applyMatrix4(e.matrixWorld)}transformDirection(e){let t=this.x,n=this.y,r=this.z,i=e.elements;return this.x=i[0]*t+i[4]*n+i[8]*r,this.y=i[1]*t+i[5]*n+i[9]*r,this.z=i[2]*t+i[6]*n+i[10]*r,this.normalize()}divide(e){return this.x/=e.x,this.y/=e.y,this.z/=e.z,this}divideScalar(e){return this.multiplyScalar(1/e)}min(e){return this.x=Math.min(this.x,e.x),this.y=Math.min(this.y,e.y),this.z=Math.min(this.z,e.z),this}max(e){return this.x=Math.max(this.x,e.x),this.y=Math.max(this.y,e.y),this.z=Math.max(this.z,e.z),this}clamp(e,t){return this.x=W(this.x,e.x,t.x),this.y=W(this.y,e.y,t.y),this.z=W(this.z,e.z,t.z),this}clampScalar(e,t){return this.x=W(this.x,e,t),this.y=W(this.y,e,t),this.z=W(this.z,e,t),this}clampLength(e,t){let n=this.length();return this.divideScalar(n||1).multiplyScalar(W(n,e,t))}floor(){return this.x=Math.floor(this.x),this.y=Math.floor(this.y),this.z=Math.floor(this.z),this}ceil(){return this.x=Math.ceil(this.x),this.y=Math.ceil(this.y),this.z=Math.ceil(this.z),this}round(){return this.x=Math.round(this.x),this.y=Math.round(this.y),this.z=Math.round(this.z),this}roundToZero(){return this.x=Math.trunc(this.x),this.y=Math.trunc(this.y),this.z=Math.trunc(this.z),this}negate(){return this.x=-this.x,this.y=-this.y,this.z=-this.z,this}dot(e){return this.x*e.x+this.y*e.y+this.z*e.z}lengthSq(){return this.x*this.x+this.y*this.y+this.z*this.z}length(){return Math.sqrt(this.x*this.x+this.y*this.y+this.z*this.z)}manhattanLength(){return Math.abs(this.x)+Math.abs(this.y)+Math.abs(this.z)}normalize(){return this.divideScalar(this.length()||1)}setLength(e){return this.normalize().multiplyScalar(e)}lerp(e,t){return this.x+=(e.x-this.x)*t,this.y+=(e.y-this.y)*t,this.z+=(e.z-this.z)*t,this}lerpVectors(e,t,n){return this.x=e.x+(t.x-e.x)*n,this.y=e.y+(t.y-e.y)*n,this.z=e.z+(t.z-e.z)*n,this}cross(e){return this.crossVectors(this,e)}crossVectors(e,t){let n=e.x,r=e.y,i=e.z,a=t.x,o=t.y,s=t.z;return this.x=r*s-i*o,this.y=i*a-n*s,this.z=n*o-r*a,this}projectOnVector(e){let t=e.lengthSq();if(t===0)return this.set(0,0,0);let n=e.dot(this)/t;return this.copy(e).multiplyScalar(n)}projectOnPlane(e){return oi.copy(this).projectOnVector(e),this.sub(oi)}reflect(e){return this.sub(oi.copy(e).multiplyScalar(2*this.dot(e)))}angleTo(e){let t=Math.sqrt(this.lengthSq()*e.lengthSq());if(t===0)return Math.PI/2;let n=this.dot(e)/t;return Math.acos(W(n,-1,1))}distanceTo(e){return Math.sqrt(this.distanceToSquared(e))}distanceToSquared(e){let t=this.x-e.x,n=this.y-e.y,r=this.z-e.z;return t*t+n*n+r*r}manhattanDistanceTo(e){return Math.abs(this.x-e.x)+Math.abs(this.y-e.y)+Math.abs(this.z-e.z)}setFromSpherical(e){return this.setFromSphericalCoords(e.radius,e.phi,e.theta)}setFromSphericalCoords(e,t,n){let r=Math.sin(t)*e;return this.x=r*Math.sin(n),this.y=Math.cos(t)*e,this.z=r*Math.cos(n),this}setFromCylindrical(e){return this.setFromCylindricalCoords(e.radius,e.theta,e.y)}setFromCylindricalCoords(e,t,n){return this.x=e*Math.sin(t),this.y=n,this.z=e*Math.cos(t),this}setFromMatrixPosition(e){let t=e.elements;return this.x=t[12],this.y=t[13],this.z=t[14],this}setFromMatrixScale(e){let t=this.setFromMatrixColumn(e,0).length(),n=this.setFromMatrixColumn(e,1).length(),r=this.setFromMatrixColumn(e,2).length();return this.x=t,this.y=n,this.z=r,this}setFromMatrixColumn(e,t){return this.fromArray(e.elements,t*4)}setFromMatrix3Column(e,t){return this.fromArray(e.elements,t*3)}setFromEuler(e){return this.x=e._x,this.y=e._y,this.z=e._z,this}setFromColor(e){return this.x=e.r,this.y=e.g,this.z=e.b,this}equals(e){return e.x===this.x&&e.y===this.y&&e.z===this.z}fromArray(e,t=0){return this.x=e[t],this.y=e[t+1],this.z=e[t+2],this}toArray(e=[],t=0){return e[t]=this.x,e[t+1]=this.y,e[t+2]=this.z,e}fromBufferAttribute(e,t){return this.x=e.getX(t),this.y=e.getY(t),this.z=e.getZ(t),this}random(){return this.x=Math.random(),this.y=Math.random(),this.z=Math.random(),this}randomDirection(){let e=Math.random()*Math.PI*2,t=Math.random()*2-1,n=Math.sqrt(1-t*t);return this.x=n*Math.cos(e),this.y=t,this.z=n*Math.sin(e),this}*[Symbol.iterator](){yield this.x,yield this.y,yield this.z}},oi=new K,si=new ai,q=class{static{this.prototype.isMatrix3=!0}constructor(e,t,n,r,i,a,o,s,c){this.elements=[1,0,0,0,1,0,0,0,1],e!==void 0&&this.set(e,t,n,r,i,a,o,s,c)}set(e,t,n,r,i,a,o,s,c){let l=this.elements;return l[0]=e,l[1]=r,l[2]=o,l[3]=t,l[4]=i,l[5]=s,l[6]=n,l[7]=a,l[8]=c,this}identity(){return this.set(1,0,0,0,1,0,0,0,1),this}copy(e){let t=this.elements,n=e.elements;return t[0]=n[0],t[1]=n[1],t[2]=n[2],t[3]=n[3],t[4]=n[4],t[5]=n[5],t[6]=n[6],t[7]=n[7],t[8]=n[8],this}extractBasis(e,t,n){return e.setFromMatrix3Column(this,0),t.setFromMatrix3Column(this,1),n.setFromMatrix3Column(this,2),this}setFromMatrix4(e){let t=e.elements;return this.set(t[0],t[4],t[8],t[1],t[5],t[9],t[2],t[6],t[10]),this}multiply(e){return this.multiplyMatrices(this,e)}premultiply(e){return this.multiplyMatrices(e,this)}multiplyMatrices(e,t){let n=e.elements,r=t.elements,i=this.elements,a=n[0],o=n[3],s=n[6],c=n[1],l=n[4],u=n[7],d=n[2],f=n[5],p=n[8],m=r[0],h=r[3],g=r[6],_=r[1],v=r[4],y=r[7],b=r[2],x=r[5],S=r[8];return i[0]=a*m+o*_+s*b,i[3]=a*h+o*v+s*x,i[6]=a*g+o*y+s*S,i[1]=c*m+l*_+u*b,i[4]=c*h+l*v+u*x,i[7]=c*g+l*y+u*S,i[2]=d*m+f*_+p*b,i[5]=d*h+f*v+p*x,i[8]=d*g+f*y+p*S,this}multiplyScalar(e){let t=this.elements;return t[0]*=e,t[3]*=e,t[6]*=e,t[1]*=e,t[4]*=e,t[7]*=e,t[2]*=e,t[5]*=e,t[8]*=e,this}determinant(){let e=this.elements,t=e[0],n=e[1],r=e[2],i=e[3],a=e[4],o=e[5],s=e[6],c=e[7],l=e[8];return t*a*l-t*o*c-n*i*l+n*o*s+r*i*c-r*a*s}invert(){let e=this.elements,t=e[0],n=e[1],r=e[2],i=e[3],a=e[4],o=e[5],s=e[6],c=e[7],l=e[8],u=l*a-o*c,d=o*s-l*i,f=c*i-a*s,p=t*u+n*d+r*f;if(p===0)return this.set(0,0,0,0,0,0,0,0,0);let m=1/p;return e[0]=u*m,e[1]=(r*c-l*n)*m,e[2]=(o*n-r*a)*m,e[3]=d*m,e[4]=(l*t-r*s)*m,e[5]=(r*i-o*t)*m,e[6]=f*m,e[7]=(n*s-c*t)*m,e[8]=(a*t-n*i)*m,this}transpose(){let e,t=this.elements;return e=t[1],t[1]=t[3],t[3]=e,e=t[2],t[2]=t[6],t[6]=e,e=t[5],t[5]=t[7],t[7]=e,this}getNormalMatrix(e){return this.setFromMatrix4(e).invert().transpose()}transposeIntoArray(e){let t=this.elements;return e[0]=t[0],e[1]=t[3],e[2]=t[6],e[3]=t[1],e[4]=t[4],e[5]=t[7],e[6]=t[2],e[7]=t[5],e[8]=t[8],this}setUvTransform(e,t,n,r,i,a,o){let s=Math.cos(i),c=Math.sin(i);return this.set(n*s,n*c,-n*(s*a+c*o)+a+e,-r*c,r*s,-r*(-c*a+s*o)+o+t,0,0,1),this}scale(e,t){return Sr(`Matrix3: .scale() is deprecated. Use .makeScale() instead.`),this.premultiply(ci.makeScale(e,t)),this}rotate(e){return Sr(`Matrix3: .rotate() is deprecated. Use .makeRotation() instead.`),this.premultiply(ci.makeRotation(-e)),this}translate(e,t){return Sr(`Matrix3: .translate() is deprecated. Use .makeTranslation() instead.`),this.premultiply(ci.makeTranslation(e,t)),this}makeTranslation(e,t){return e.isVector2?this.set(1,0,e.x,0,1,e.y,0,0,1):this.set(1,0,e,0,1,t,0,0,1),this}makeRotation(e){let t=Math.cos(e),n=Math.sin(e);return this.set(t,-n,0,n,t,0,0,0,1),this}makeScale(e,t){return this.set(e,0,0,0,t,0,0,0,1),this}equals(e){let t=this.elements,n=e.elements;for(let e=0;e<9;e++)if(t[e]!==n[e])return!1;return!0}fromArray(e,t=0){for(let n=0;n<9;n++)this.elements[n]=e[n+t];return this}toArray(e=[],t=0){let n=this.elements;return e[t]=n[0],e[t+1]=n[1],e[t+2]=n[2],e[t+3]=n[3],e[t+4]=n[4],e[t+5]=n[5],e[t+6]=n[6],e[t+7]=n[7],e[t+8]=n[8],e}clone(){return new this.constructor().fromArray(this.elements)}},ci=new q,li=new q().set(.4123908,.3575843,.1804808,.212639,.7151687,.0721923,.0193308,.1191948,.9505322),ui=new q().set(3.2409699,-1.5373832,-.4986108,-.9692436,1.8759675,.0415551,.0556301,-.203977,1.0569715),J=function(){let e={enabled:!0,workingColorSpace:ur,spaces:{},convert:function(e,t,n){return this.enabled===!1||t===n||!t||!n||(this.spaces[t].transfer===`srgb`&&(e.r=di(e.r),e.g=di(e.g),e.b=di(e.b)),this.spaces[t].primaries!==this.spaces[n].primaries&&(e.applyMatrix3(this.spaces[t].toXYZ),e.applyMatrix3(this.spaces[n].fromXYZ)),this.spaces[n].transfer===`srgb`&&(e.r=fi(e.r),e.g=fi(e.g),e.b=fi(e.b))),e},workingToColorSpace:function(e,t){return this.convert(e,this.workingColorSpace,t)},colorSpaceToWorking:function(e,t){return this.convert(e,t,this.workingColorSpace)},getPrimaries:function(e){return this.spaces[e].primaries},getTransfer:function(e){return e===``?dr:this.spaces[e].transfer},getToneMappingMode:function(e){return this.spaces[e].outputColorSpaceConfig.toneMappingMode||`standard`},getLuminanceCoefficients:function(e,t=this.workingColorSpace){return e.fromArray(this.spaces[t].luminanceCoefficients)},define:function(e){Object.assign(this.spaces,e)},_getMatrix:function(e,t,n){return e.copy(this.spaces[n].fromXYZ).multiply(this.spaces[t].toXYZ)},_getDrawingBufferColorSpace:function(e){return this.spaces[e].outputColorSpaceConfig.drawingBufferColorSpace},_getUnpackColorSpace:function(e=this.workingColorSpace){return this.spaces[e].workingColorSpaceConfig.unpackColorSpace}},t=[.64,.33,.3,.6,.15,.06],n=[.2126,.7152,.0722],r=[.3127,.329];return e.define({[ur]:{primaries:t,whitePoint:r,transfer:dr,toXYZ:li,fromXYZ:ui,luminanceCoefficients:n,workingColorSpaceConfig:{unpackColorSpace:lr},outputColorSpaceConfig:{drawingBufferColorSpace:lr}},[lr]:{primaries:t,whitePoint:r,transfer:fr,toXYZ:li,fromXYZ:ui,luminanceCoefficients:n,outputColorSpaceConfig:{drawingBufferColorSpace:lr}}}),e}();function di(e){return e<.04045?e*.0773993808:(e*.9478672986+.0521327014)**2.4}function fi(e){return e<.0031308?e*12.92:1.055*e**.41666-.055}var pi,mi=class{static getDataURL(e,t=`image/png`){if(/^data:/i.test(e.src)||typeof HTMLCanvasElement>`u`)return e.src;let n;if(e instanceof HTMLCanvasElement)n=e;else{pi===void 0&&(pi=vr(`canvas`)),pi.width=e.width,pi.height=e.height;let t=pi.getContext(`2d`);e instanceof ImageData?t.putImageData(e,0,0):t.drawImage(e,0,0,e.width,e.height),n=pi}return n.toDataURL(t)}static sRGBToLinear(e){if(typeof HTMLImageElement<`u`&&e instanceof HTMLImageElement||typeof HTMLCanvasElement<`u`&&e instanceof HTMLCanvasElement||typeof ImageBitmap<`u`&&e instanceof ImageBitmap){let t=vr(`canvas`);t.width=e.width,t.height=e.height;let n=t.getContext(`2d`);n.drawImage(e,0,0,e.width,e.height);let r=n.getImageData(0,0,e.width,e.height),i=r.data;for(let e=0;e<i.length;e++)i[e]=di(i[e]/255)*255;return n.putImageData(r,0,0),t}if(e.data){let t=e.data.slice(0);for(let e=0;e<t.length;e++)t instanceof Uint8Array||t instanceof Uint8ClampedArray?t[e]=Math.floor(di(t[e]/255)*255):t[e]=di(t[e]);return{data:t,width:e.width,height:e.height}}return H(`ImageUtils.sRGBToLinear(): Unsupported image type. No color space conversion applied.`),e}},hi=0,gi=class{constructor(e=null){this.isTextureSource=!0,Object.defineProperty(this,"id",{value:hi++}),this.uuid=ti(),this.data=e,this.dataReady=!0,this.version=0}getSize(e){let t=this.data;return typeof HTMLVideoElement<`u`&&t instanceof HTMLVideoElement?e.set(t.videoWidth,t.videoHeight,0):typeof VideoFrame<`u`&&t instanceof VideoFrame?e.set(t.displayWidth,t.displayHeight,0):t===null?e.set(0,0,0):e.set(t.width||0,t.height||0,t.depth||0),e}set needsUpdate(e){e===!0&&this.version++}toJSON(e){let t=e===void 0||typeof e==`string`;if(!t&&e.images[this.uuid]!==void 0)return e.images[this.uuid];let n={uuid:this.uuid,url:``},r=this.data;if(r!==null){let e;if(Array.isArray(r)){e=[];for(let t=0,n=r.length;t<n;t++)r[t].isDataTexture?e.push(_i(r[t].image)):e.push(_i(r[t]))}else e=_i(r);n.url=e}return t||(e.images[this.uuid]=n),n}};function _i(e){return typeof HTMLImageElement<`u`&&e instanceof HTMLImageElement||typeof HTMLCanvasElement<`u`&&e instanceof HTMLCanvasElement||typeof ImageBitmap<`u`&&e instanceof ImageBitmap?mi.getDataURL(e):e.data?{data:Array.from(e.data),width:e.width,height:e.height,type:e.data.constructor.name}:(H(`Texture: Unable to serialize Texture.`),{})}var vi=0,yi=new K,bi=class e extends wr{constructor(t=e.DEFAULT_IMAGE,n=e.DEFAULT_MAPPING,r=ve,i=ve,a=Se,o=we,s=ut,c=Te,l=e.DEFAULT_ANISOTROPY,u=``){super(),this.isTexture=!0,Object.defineProperty(this,"id",{value:vi++}),this.uuid=ti(),this.name=``,this.source=new gi(t),this.mipmaps=[],this.mapping=n,this.channel=0,this.wrapS=r,this.wrapT=i,this.magFilter=a,this.minFilter=o,this.anisotropy=l,this.format=s,this.internalFormat=null,this.type=c,this.offset=new G(0,0),this.repeat=new G(1,1),this.center=new G(0,0),this.rotation=0,this.matrixAutoUpdate=!0,this.matrix=new q,this.generateMipmaps=!0,this.mipmapsAutoUpdate=!0,this.premultiplyAlpha=!1,this.flipY=!0,this.unpackAlignment=4,this.colorSpace=u,this.userData={},this.updateRanges=[],this.version=0,this.onUpdate=null,this.renderTarget=null,this.isRenderTargetTexture=!1,this.isArrayTexture=!!(t&&t.depth&&t.depth>1),this.pmremVersion=0,this.isPMREMTexture=!1,this.normalized=!1}get width(){return this.source.getSize(yi).x}get height(){return this.source.getSize(yi).y}get depth(){return this.source.getSize(yi).z}get image(){return this.source.data}set image(e){this.source.data=e}updateMatrix(){this.matrix.setUvTransform(this.offset.x,this.offset.y,this.repeat.x,this.repeat.y,this.rotation,this.center.x,this.center.y)}addUpdateRange(e,t){this.updateRanges.push({start:e,count:t})}clearUpdateRanges(){this.updateRanges.length=0}clone(){return new this.constructor().copy(this)}copy(e){return this.name=e.name,this.source=e.source,this.mipmaps=e.mipmaps.slice(0),this.mapping=e.mapping,this.channel=e.channel,this.wrapS=e.wrapS,this.wrapT=e.wrapT,this.magFilter=e.magFilter,this.minFilter=e.minFilter,this.anisotropy=e.anisotropy,this.format=e.format,this.internalFormat=e.internalFormat,this.type=e.type,this.normalized=e.normalized,this.offset.copy(e.offset),this.repeat.copy(e.repeat),this.center.copy(e.center),this.rotation=e.rotation,this.matrixAutoUpdate=e.matrixAutoUpdate,this.matrix.copy(e.matrix),this.generateMipmaps=e.generateMipmaps,this.mipmapsAutoUpdate=e.mipmapsAutoUpdate,this.premultiplyAlpha=e.premultiplyAlpha,this.flipY=e.flipY,this.unpackAlignment=e.unpackAlignment,this.colorSpace=e.colorSpace,this.renderTarget=e.renderTarget,this.isRenderTargetTexture=e.isRenderTargetTexture,this.isPMREMTexture=e.isPMREMTexture,this.isArrayTexture=e.isArrayTexture,this.userData=JSON.parse(JSON.stringify(e.userData)),this.needsUpdate=!0,this}setValues(e){for(let t in e){let n=e[t];if(n===void 0){H(`Texture.setValues(): parameter '${t}' has value of undefined.`);continue}let r=this[t];r===void 0?H(`Texture.setValues(): property '${t}' does not exist.`):r&&n&&r.isVector2&&n.isVector2||r&&n&&r.isVector3&&n.isVector3||r&&n&&r.isMatrix3&&n.isMatrix3?r.copy(n):this[t]=n}}toJSON(e){let t=e===void 0||typeof e==`string`;if(!t&&e.textures[this.uuid]!==void 0)return e.textures[this.uuid];let n={metadata:{version:4.7,type:`Texture`,generator:`Texture.toJSON`},uuid:this.uuid,name:this.name,image:this.source.toJSON(e).uuid,mapping:this.mapping,channel:this.channel,repeat:[this.repeat.x,this.repeat.y],offset:[this.offset.x,this.offset.y],center:[this.center.x,this.center.y],rotation:this.rotation,wrap:[this.wrapS,this.wrapT],format:this.format,internalFormat:this.internalFormat,type:this.type,normalized:this.normalized,colorSpace:this.colorSpace,minFilter:this.minFilter,magFilter:this.magFilter,anisotropy:this.anisotropy,flipY:this.flipY,generateMipmaps:this.generateMipmaps,mipmapsAutoUpdate:this.mipmapsAutoUpdate,premultiplyAlpha:this.premultiplyAlpha,unpackAlignment:this.unpackAlignment};return Object.keys(this.userData).length>0&&(n.userData=this.userData),t||(e.textures[this.uuid]=n),n}dispose(){this.dispatchEvent({type:`dispose`})}transformUv(e){if(this.mapping!==300)return e;if(e.applyMatrix3(this.matrix),e.x<0||e.x>1)switch(this.wrapS){case _e:e.x-=Math.floor(e.x);break;case ve:e.x=e.x<0?0:1;break;case ye:Math.abs(Math.floor(e.x)%2)===1?e.x=Math.ceil(e.x)-e.x:e.x-=Math.floor(e.x)}if(e.y<0||e.y>1)switch(this.wrapT){case _e:e.y-=Math.floor(e.y);break;case ve:e.y=e.y<0?0:1;break;case ye:Math.abs(Math.floor(e.y)%2)===1?e.y=Math.ceil(e.y)-e.y:e.y-=Math.floor(e.y)}return this.flipY&&(e.y=1-e.y),e}set needsUpdate(e){e===!0&&(this.version++,this.source.needsUpdate=!0)}set needsPMREMUpdate(e){e===!0&&this.pmremVersion++}};bi.DEFAULT_IMAGE=null,bi.DEFAULT_MAPPING=300,bi.DEFAULT_ANISOTROPY=1;var xi=class{static{this.prototype.isVector4=!0}constructor(e=0,t=0,n=0,r=1){this.x=e,this.y=t,this.z=n,this.w=r}get width(){return this.z}set width(e){this.z=e}get height(){return this.w}set height(e){this.w=e}set(e,t,n,r){return this.x=e,this.y=t,this.z=n,this.w=r,this}setScalar(e){return this.x=e,this.y=e,this.z=e,this.w=e,this}setX(e){return this.x=e,this}setY(e){return this.y=e,this}setZ(e){return this.z=e,this}setW(e){return this.w=e,this}setComponent(e,t){switch(e){case 0:this.x=t;break;case 1:this.y=t;break;case 2:this.z=t;break;case 3:this.w=t;break;default:throw Error(`THREE.Vector4: index is out of range: `+e)}return this}getComponent(e){switch(e){case 0:return this.x;case 1:return this.y;case 2:return this.z;case 3:return this.w;default:throw Error(`THREE.Vector4: index is out of range: `+e)}}clone(){return new this.constructor(this.x,this.y,this.z,this.w)}copy(e){return this.x=e.x,this.y=e.y,this.z=e.z,this.w=e.w===void 0?1:e.w,this}add(e){return this.x+=e.x,this.y+=e.y,this.z+=e.z,this.w+=e.w,this}addScalar(e){return this.x+=e,this.y+=e,this.z+=e,this.w+=e,this}addVectors(e,t){return this.x=e.x+t.x,this.y=e.y+t.y,this.z=e.z+t.z,this.w=e.w+t.w,this}addScaledVector(e,t){return this.x+=e.x*t,this.y+=e.y*t,this.z+=e.z*t,this.w+=e.w*t,this}sub(e){return this.x-=e.x,this.y-=e.y,this.z-=e.z,this.w-=e.w,this}subScalar(e){return this.x-=e,this.y-=e,this.z-=e,this.w-=e,this}subVectors(e,t){return this.x=e.x-t.x,this.y=e.y-t.y,this.z=e.z-t.z,this.w=e.w-t.w,this}multiply(e){return this.x*=e.x,this.y*=e.y,this.z*=e.z,this.w*=e.w,this}multiplyScalar(e){return this.x*=e,this.y*=e,this.z*=e,this.w*=e,this}applyMatrix4(e){let t=this.x,n=this.y,r=this.z,i=this.w,a=e.elements;return this.x=a[0]*t+a[4]*n+a[8]*r+a[12]*i,this.y=a[1]*t+a[5]*n+a[9]*r+a[13]*i,this.z=a[2]*t+a[6]*n+a[10]*r+a[14]*i,this.w=a[3]*t+a[7]*n+a[11]*r+a[15]*i,this}divide(e){return this.x/=e.x,this.y/=e.y,this.z/=e.z,this.w/=e.w,this}divideScalar(e){return this.multiplyScalar(1/e)}setAxisAngleFromQuaternion(e){let t=W(e.w,-1,1);this.w=2*Math.acos(t);let n=Math.sqrt(1-t*t);return n<1e-4?(this.x=1,this.y=0,this.z=0):(this.x=e.x/n,this.y=e.y/n,this.z=e.z/n),this}setAxisAngleFromRotationMatrix(e){let t,n,r,i,a=e.elements,o=a[0],s=a[4],c=a[8],l=a[1],u=a[5],d=a[9],f=a[2],p=a[6],m=a[10];if(Math.abs(s-l)<.01&&Math.abs(c-f)<.01&&Math.abs(d-p)<.01){if(Math.abs(s+l)<.1&&Math.abs(c+f)<.1&&Math.abs(d+p)<.1&&Math.abs(o+u+m-3)<.1)return this.set(1,0,0,0),this;t=Math.PI;let e=(o+1)/2,a=(u+1)/2,h=(m+1)/2,g=(s+l)/4,_=(c+f)/4,v=(d+p)/4;return e>a&&e>h?e<.01?(n=0,i=r=.707106781):(n=Math.sqrt(e),r=g/n,i=_/n):a>h?a<.01?(n=.707106781,r=0,i=.707106781):(r=Math.sqrt(a),n=g/r,i=v/r):h<.01?(r=n=.707106781,i=0):(i=Math.sqrt(h),n=_/i,r=v/i),this.set(n,r,i,t),this}let h=Math.sqrt((p-d)*(p-d)+(c-f)*(c-f)+(l-s)*(l-s));return Math.abs(h)<.001&&(h=1),this.x=(p-d)/h,this.y=(c-f)/h,this.z=(l-s)/h,this.w=Math.acos((o+u+m-1)/2),this}setFromMatrixPosition(e){let t=e.elements;return this.x=t[12],this.y=t[13],this.z=t[14],this.w=t[15],this}min(e){return this.x=Math.min(this.x,e.x),this.y=Math.min(this.y,e.y),this.z=Math.min(this.z,e.z),this.w=Math.min(this.w,e.w),this}max(e){return this.x=Math.max(this.x,e.x),this.y=Math.max(this.y,e.y),this.z=Math.max(this.z,e.z),this.w=Math.max(this.w,e.w),this}clamp(e,t){return this.x=W(this.x,e.x,t.x),this.y=W(this.y,e.y,t.y),this.z=W(this.z,e.z,t.z),this.w=W(this.w,e.w,t.w),this}clampScalar(e,t){return this.x=W(this.x,e,t),this.y=W(this.y,e,t),this.z=W(this.z,e,t),this.w=W(this.w,e,t),this}clampLength(e,t){let n=this.length();return this.divideScalar(n||1).multiplyScalar(W(n,e,t))}floor(){return this.x=Math.floor(this.x),this.y=Math.floor(this.y),this.z=Math.floor(this.z),this.w=Math.floor(this.w),this}ceil(){return this.x=Math.ceil(this.x),this.y=Math.ceil(this.y),this.z=Math.ceil(this.z),this.w=Math.ceil(this.w),this}round(){return this.x=Math.round(this.x),this.y=Math.round(this.y),this.z=Math.round(this.z),this.w=Math.round(this.w),this}roundToZero(){return this.x=Math.trunc(this.x),this.y=Math.trunc(this.y),this.z=Math.trunc(this.z),this.w=Math.trunc(this.w),this}negate(){return this.x=-this.x,this.y=-this.y,this.z=-this.z,this.w=-this.w,this}dot(e){return this.x*e.x+this.y*e.y+this.z*e.z+this.w*e.w}lengthSq(){return this.x*this.x+this.y*this.y+this.z*this.z+this.w*this.w}length(){return Math.sqrt(this.x*this.x+this.y*this.y+this.z*this.z+this.w*this.w)}manhattanLength(){return Math.abs(this.x)+Math.abs(this.y)+Math.abs(this.z)+Math.abs(this.w)}normalize(){return this.divideScalar(this.length()||1)}setLength(e){return this.normalize().multiplyScalar(e)}lerp(e,t){return this.x+=(e.x-this.x)*t,this.y+=(e.y-this.y)*t,this.z+=(e.z-this.z)*t,this.w+=(e.w-this.w)*t,this}lerpVectors(e,t,n){return this.x=e.x+(t.x-e.x)*n,this.y=e.y+(t.y-e.y)*n,this.z=e.z+(t.z-e.z)*n,this.w=e.w+(t.w-e.w)*n,this}equals(e){return e.x===this.x&&e.y===this.y&&e.z===this.z&&e.w===this.w}fromArray(e,t=0){return this.x=e[t],this.y=e[t+1],this.z=e[t+2],this.w=e[t+3],this}toArray(e=[],t=0){return e[t]=this.x,e[t+1]=this.y,e[t+2]=this.z,e[t+3]=this.w,e}fromBufferAttribute(e,t){return this.x=e.getX(t),this.y=e.getY(t),this.z=e.getZ(t),this.w=e.getW(t),this}random(){return this.x=Math.random(),this.y=Math.random(),this.z=Math.random(),this.w=Math.random(),this}*[Symbol.iterator](){yield this.x,yield this.y,yield this.z,yield this.w}},Si=class extends wr{constructor(e=1,t=1,n={}){super(),n=Object.assign({generateMipmaps:!1,internalFormat:null,minFilter:Se,depthBuffer:!0,stencilBuffer:!1,resolveColorBuffer:!0,resolveDepthBuffer:!0,resolveStencilBuffer:!0,storeMultisampledColorBuffer:!0,storeMultisampledDepthBuffer:!0,storeMultisampledStencilBuffer:!0,depthTexture:null,samples:0,count:1,depth:1,multiview:!1,useArrayDepthTexture:!1},n),this.isRenderTarget=!0,this.width=e,this.height=t,this.depth=n.depth,this.scissor=new xi(0,0,e,t),this.scissorTest=!1,this.viewport=new xi(0,0,e,t),this.textures=[];let r=n.count;for(let i=0;i<r;i++)this.textures[i]=new bi({width:e,height:t,depth:n.depth}),this.textures[i].isRenderTargetTexture=!0,this.textures[i].renderTarget=this;this._setTextureOptions(n),this.depthBuffer=n.depthBuffer,this.stencilBuffer=n.stencilBuffer,this.resolveColorBuffer=n.resolveColorBuffer,this.resolveDepthBuffer=n.resolveDepthBuffer,this.resolveStencilBuffer=n.resolveStencilBuffer,this.storeMultisampledColorBuffer=n.storeMultisampledColorBuffer,this.storeMultisampledDepthBuffer=n.storeMultisampledDepthBuffer,this.storeMultisampledStencilBuffer=n.storeMultisampledStencilBuffer,this._depthTexture=null,this.depthTexture=n.depthTexture,this.samples=n.samples,this.multiview=n.multiview,this.useArrayDepthTexture=n.useArrayDepthTexture}_setTextureOptions(e={}){let t={minFilter:Se,generateMipmaps:!1,flipY:!1,internalFormat:null};e.mapping!==void 0&&(t.mapping=e.mapping),e.wrapS!==void 0&&(t.wrapS=e.wrapS),e.wrapT!==void 0&&(t.wrapT=e.wrapT),e.wrapR!==void 0&&(t.wrapR=e.wrapR),e.magFilter!==void 0&&(t.magFilter=e.magFilter),e.minFilter!==void 0&&(t.minFilter=e.minFilter),e.format!==void 0&&(t.format=e.format),e.type!==void 0&&(t.type=e.type),e.anisotropy!==void 0&&(t.anisotropy=e.anisotropy),e.colorSpace!==void 0&&(t.colorSpace=e.colorSpace),e.flipY!==void 0&&(t.flipY=e.flipY),e.generateMipmaps!==void 0&&(t.generateMipmaps=e.generateMipmaps),e.mipmapsAutoUpdate!==void 0&&(t.mipmapsAutoUpdate=e.mipmapsAutoUpdate),e.internalFormat!==void 0&&(t.internalFormat=e.internalFormat);for(let e=0;e<this.textures.length;e++)this.textures[e].setValues(t)}get texture(){return this.textures[0]}set texture(e){this.textures[0]=e}set depthTexture(e){this._depthTexture!==null&&this._depthTexture.renderTarget===this&&(this._depthTexture.renderTarget=null),e!==null&&e.renderTarget===null&&(e.renderTarget=this),this._depthTexture=e}get depthTexture(){return this._depthTexture}setSize(e,t,n=1){if(this.width!==e||this.height!==t||this.depth!==n){this.width=e,this.height=t,this.depth=n;for(let r=0,i=this.textures.length;r<i;r++){let i=this.textures[r],a=i.images?i.images[0]:i.image;a.width=e,a.height=t,a.depth=n,i.isData3DTexture!==!0&&(i.isArrayTexture=a.depth>1)}let r=this._depthTexture;this.textures.length===0&&r!==null&&r.renderTarget===this&&(r.image.width=e,r.image.height=t,r.image.depth=n),this.dispose()}this.viewport.set(0,0,e,t),this.scissor.set(0,0,e,t)}clone(){return new this.constructor().copy(this)}copy(e){this.width=e.width,this.height=e.height,this.depth=e.depth,this.scissor.copy(e.scissor),this.scissorTest=e.scissorTest,this.viewport.copy(e.viewport),this.textures.length=0;for(let t=0,n=e.textures.length;t<n;t++){this.textures[t]=e.textures[t].clone(),this.textures[t].isRenderTargetTexture=!0,this.textures[t].renderTarget=this;let n=Object.assign({},e.textures[t].image);this.textures[t].source=new gi(n)}if(this.depthBuffer=e.depthBuffer,this.stencilBuffer=e.stencilBuffer,this.resolveColorBuffer=e.resolveColorBuffer,this.resolveDepthBuffer=e.resolveDepthBuffer,this.resolveStencilBuffer=e.resolveStencilBuffer,this.storeMultisampledColorBuffer=e.storeMultisampledColorBuffer,this.storeMultisampledDepthBuffer=e.storeMultisampledDepthBuffer,this.storeMultisampledStencilBuffer=e.storeMultisampledStencilBuffer,e.depthTexture!==null){if(e.depthTexture.renderTarget===e){let t=e.depthTexture.clone();t.renderTarget=null,this.depthTexture=t}else this.depthTexture=e.depthTexture}else this.depthTexture=null;return this.samples=e.samples,this.multiview=e.multiview,this.useArrayDepthTexture=e.useArrayDepthTexture,this}dispose(){this.dispatchEvent({type:`dispose`})}},Ci=class extends Si{constructor(e=1,t=1,n={}){super(e,t,n),this.isWebGLRenderTarget=!0}},wi=class extends bi{constructor(e=null,t=1,n=1,r=1){super(null),this.isDataArrayTexture=!0,this.image={data:e,width:t,height:n,depth:r},this.magFilter=be,this.minFilter=be,this.wrapR=ve,this.generateMipmaps=!1,this.flipY=!1,this.unpackAlignment=1,this.layerUpdates=new Set}copy(e){return super.copy(e),this.wrapR=e.wrapR,this}addLayerUpdate(e){this.layerUpdates.add(e)}clearLayerUpdates(){this.layerUpdates.clear()}},Ti=class extends bi{constructor(e=null,t=1,n=1,r=1){super(null),this.isData3DTexture=!0,this.image={data:e,width:t,height:n,depth:r},this.magFilter=be,this.minFilter=be,this.wrapR=ve,this.generateMipmaps=!1,this.flipY=!1,this.unpackAlignment=1}copy(e){return super.copy(e),this.wrapR=e.wrapR,this}},Ei=class e{static{this.prototype.isMatrix4=!0}constructor(e,t,n,r,i,a,o,s,c,l,u,d,f,p,m,h){this.elements=[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1],e!==void 0&&this.set(e,t,n,r,i,a,o,s,c,l,u,d,f,p,m,h)}set(e,t,n,r,i,a,o,s,c,l,u,d,f,p,m,h){let g=this.elements;return g[0]=e,g[4]=t,g[8]=n,g[12]=r,g[1]=i,g[5]=a,g[9]=o,g[13]=s,g[2]=c,g[6]=l,g[10]=u,g[14]=d,g[3]=f,g[7]=p,g[11]=m,g[15]=h,this}identity(){return this.set(1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1),this}clone(){return new e().fromArray(this.elements)}copy(e){let t=this.elements,n=e.elements;return t[0]=n[0],t[1]=n[1],t[2]=n[2],t[3]=n[3],t[4]=n[4],t[5]=n[5],t[6]=n[6],t[7]=n[7],t[8]=n[8],t[9]=n[9],t[10]=n[10],t[11]=n[11],t[12]=n[12],t[13]=n[13],t[14]=n[14],t[15]=n[15],this}copyPosition(e){let t=this.elements,n=e.elements;return t[12]=n[12],t[13]=n[13],t[14]=n[14],this}setFromMatrix3(e){let t=e.elements;return this.set(t[0],t[3],t[6],0,t[1],t[4],t[7],0,t[2],t[5],t[8],0,0,0,0,1),this}extractBasis(e,t,n){return this.determinantAffine()===0?(e.set(1,0,0),t.set(0,1,0),n.set(0,0,1)):(e.setFromMatrixColumn(this,0),t.setFromMatrixColumn(this,1),n.setFromMatrixColumn(this,2)),this}makeBasis(e,t,n){return this.set(e.x,t.x,n.x,0,e.y,t.y,n.y,0,e.z,t.z,n.z,0,0,0,0,1),this}extractRotation(e){if(e.determinantAffine()===0)return this.identity();let t=this.elements,n=e.elements,r=1/ea.setFromMatrixColumn(e,0).length(),i=1/ea.setFromMatrixColumn(e,1).length(),a=1/ea.setFromMatrixColumn(e,2).length();return t[0]=n[0]*r,t[1]=n[1]*r,t[2]=n[2]*r,t[3]=0,t[4]=n[4]*i,t[5]=n[5]*i,t[6]=n[6]*i,t[7]=0,t[8]=n[8]*a,t[9]=n[9]*a,t[10]=n[10]*a,t[11]=0,t[12]=0,t[13]=0,t[14]=0,t[15]=1,this}makeRotationFromEuler(e){let t=this.elements,n=e.x,r=e.y,i=e.z,a=Math.cos(n),o=Math.sin(n),s=Math.cos(r),c=Math.sin(r),l=Math.cos(i),u=Math.sin(i);if(e.order===`XYZ`){let e=a*l,n=a*u,r=o*l,i=o*u;t[0]=s*l,t[4]=-s*u,t[8]=c,t[1]=n+r*c,t[5]=e-i*c,t[9]=-o*s,t[2]=i-e*c,t[6]=r+n*c,t[10]=a*s}else if(e.order===`YXZ`){let e=s*l,n=s*u,r=c*l,i=c*u;t[0]=e+i*o,t[4]=r*o-n,t[8]=a*c,t[1]=a*u,t[5]=a*l,t[9]=-o,t[2]=n*o-r,t[6]=i+e*o,t[10]=a*s}else if(e.order===`ZXY`){let e=s*l,n=s*u,r=c*l,i=c*u;t[0]=e-i*o,t[4]=-a*u,t[8]=r+n*o,t[1]=n+r*o,t[5]=a*l,t[9]=i-e*o,t[2]=-a*c,t[6]=o,t[10]=a*s}else if(e.order===`ZYX`){let e=a*l,n=a*u,r=o*l,i=o*u;t[0]=s*l,t[4]=r*c-n,t[8]=e*c+i,t[1]=s*u,t[5]=i*c+e,t[9]=n*c-r,t[2]=-c,t[6]=o*s,t[10]=a*s}else if(e.order===`YZX`){let e=a*s,n=a*c,r=o*s,i=o*c;t[0]=s*l,t[4]=i-e*u,t[8]=r*u+n,t[1]=u,t[5]=a*l,t[9]=-o*l,t[2]=-c*l,t[6]=n*u+r,t[10]=e-i*u}else if(e.order===`XZY`){let e=a*s,n=a*c,r=o*s,i=o*c;t[0]=s*l,t[4]=-u,t[8]=c*l,t[1]=e*u+i,t[5]=a*l,t[9]=n*u-r,t[2]=r*u-n,t[6]=o*l,t[10]=i*u+e}return t[3]=0,t[7]=0,t[11]=0,t[12]=0,t[13]=0,t[14]=0,t[15]=1,this}makeRotationFromQuaternion(e){return this.compose(na,e,ra)}lookAt(e,t,n){let r=this.elements;return oa.subVectors(e,t),oa.lengthSq()===0&&(oa.z=1),oa.normalize(),ia.crossVectors(n,oa),ia.lengthSq()===0&&(Math.abs(n.z)===1?oa.x+=1e-4:oa.z+=1e-4,oa.normalize(),ia.crossVectors(n,oa)),ia.normalize(),aa.crossVectors(oa,ia),r[0]=ia.x,r[4]=aa.x,r[8]=oa.x,r[1]=ia.y,r[5]=aa.y,r[9]=oa.y,r[2]=ia.z,r[6]=aa.z,r[10]=oa.z,this}multiply(e){return this.multiplyMatrices(this,e)}premultiply(e){return this.multiplyMatrices(e,this)}multiplyMatrices(e,t){let n=e.elements,r=t.elements,i=this.elements,a=n[0],o=n[4],s=n[8],c=n[12],l=n[1],u=n[5],d=n[9],f=n[13],p=n[2],m=n[6],h=n[10],g=n[14],_=n[3],v=n[7],y=n[11],b=n[15],x=r[0],S=r[4],C=r[8],w=r[12],T=r[1],E=r[5],D=r[9],O=r[13],k=r[2],A=r[6],j=r[10],M=r[14],N=r[3],ee=r[7],P=r[11],te=r[15];return i[0]=a*x+o*T+s*k+c*N,i[4]=a*S+o*E+s*A+c*ee,i[8]=a*C+o*D+s*j+c*P,i[12]=a*w+o*O+s*M+c*te,i[1]=l*x+u*T+d*k+f*N,i[5]=l*S+u*E+d*A+f*ee,i[9]=l*C+u*D+d*j+f*P,i[13]=l*w+u*O+d*M+f*te,i[2]=p*x+m*T+h*k+g*N,i[6]=p*S+m*E+h*A+g*ee,i[10]=p*C+m*D+h*j+g*P,i[14]=p*w+m*O+h*M+g*te,i[3]=_*x+v*T+y*k+b*N,i[7]=_*S+v*E+y*A+b*ee,i[11]=_*C+v*D+y*j+b*P,i[15]=_*w+v*O+y*M+b*te,this}multiplyScalar(e){let t=this.elements;return t[0]*=e,t[4]*=e,t[8]*=e,t[12]*=e,t[1]*=e,t[5]*=e,t[9]*=e,t[13]*=e,t[2]*=e,t[6]*=e,t[10]*=e,t[14]*=e,t[3]*=e,t[7]*=e,t[11]*=e,t[15]*=e,this}determinant(){let e=this.elements,t=e[0],n=e[4],r=e[8],i=e[12],a=e[1],o=e[5],s=e[9],c=e[13],l=e[2],u=e[6],d=e[10],f=e[14],p=e[3],m=e[7],h=e[11],g=e[15],_=s*f-c*d,v=o*f-c*u,y=o*d-s*u,b=a*f-c*l,x=a*d-s*l,S=a*u-o*l;return t*(m*_-h*v+g*y)-n*(p*_-h*b+g*x)+r*(p*v-m*b+g*S)-i*(p*y-m*x+h*S)}determinantAffine(){let e=this.elements,t=e[0],n=e[4],r=e[8],i=e[1],a=e[5],o=e[9],s=e[2],c=e[6],l=e[10];return t*(a*l-o*c)-n*(i*l-o*s)+r*(i*c-a*s)}transpose(){let e=this.elements,t;return t=e[1],e[1]=e[4],e[4]=t,t=e[2],e[2]=e[8],e[8]=t,t=e[6],e[6]=e[9],e[9]=t,t=e[3],e[3]=e[12],e[12]=t,t=e[7],e[7]=e[13],e[13]=t,t=e[11],e[11]=e[14],e[14]=t,this}setPosition(e,t,n){let r=this.elements;return e.isVector3?(r[12]=e.x,r[13]=e.y,r[14]=e.z):(r[12]=e,r[13]=t,r[14]=n),this}invert(){let e=this.elements,t=e[0],n=e[1],r=e[2],i=e[3],a=e[4],o=e[5],s=e[6],c=e[7],l=e[8],u=e[9],d=e[10],f=e[11],p=e[12],m=e[13],h=e[14],g=e[15],_=t*o-n*a,v=t*s-r*a,y=t*c-i*a,b=n*s-r*o,x=n*c-i*o,S=r*c-i*s,C=l*m-u*p,w=l*h-d*p,T=l*g-f*p,E=u*h-d*m,D=u*g-f*m,O=d*g-f*h,k=_*O-v*D+y*E+b*T-x*w+S*C;if(k===0)return this.set(0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0);let A=1/k;return e[0]=(o*O-s*D+c*E)*A,e[1]=(r*D-n*O-i*E)*A,e[2]=(m*S-h*x+g*b)*A,e[3]=(d*x-u*S-f*b)*A,e[4]=(s*T-a*O-c*w)*A,e[5]=(t*O-r*T+i*w)*A,e[6]=(h*y-p*S-g*v)*A,e[7]=(l*S-d*y+f*v)*A,e[8]=(a*D-o*T+c*C)*A,e[9]=(n*T-t*D-i*C)*A,e[10]=(p*x-m*y+g*_)*A,e[11]=(u*y-l*x-f*_)*A,e[12]=(o*w-a*E-s*C)*A,e[13]=(t*E-n*w+r*C)*A,e[14]=(m*v-p*b-h*_)*A,e[15]=(l*b-u*v+d*_)*A,this}scale(e){let t=this.elements,n=e.x,r=e.y,i=e.z;return t[0]*=n,t[4]*=r,t[8]*=i,t[1]*=n,t[5]*=r,t[9]*=i,t[2]*=n,t[6]*=r,t[10]*=i,t[3]*=n,t[7]*=r,t[11]*=i,this}getMaxScaleOnAxis(){let e=this.elements,t=e[0]*e[0]+e[1]*e[1]+e[2]*e[2],n=e[4]*e[4]+e[5]*e[5]+e[6]*e[6],r=e[8]*e[8]+e[9]*e[9]+e[10]*e[10];return Math.sqrt(Math.max(t,n,r))}makeTranslation(e,t,n){return e.isVector3?this.set(1,0,0,e.x,0,1,0,e.y,0,0,1,e.z,0,0,0,1):this.set(1,0,0,e,0,1,0,t,0,0,1,n,0,0,0,1),this}makeRotationX(e){let t=Math.cos(e),n=Math.sin(e);return this.set(1,0,0,0,0,t,-n,0,0,n,t,0,0,0,0,1),this}makeRotationY(e){let t=Math.cos(e),n=Math.sin(e);return this.set(t,0,n,0,0,1,0,0,-n,0,t,0,0,0,0,1),this}makeRotationZ(e){let t=Math.cos(e),n=Math.sin(e);return this.set(t,-n,0,0,n,t,0,0,0,0,1,0,0,0,0,1),this}makeRotationAxis(e,t){let n=Math.cos(t),r=Math.sin(t),i=1-n,a=e.x,o=e.y,s=e.z,c=i*a,l=i*o;return this.set(c*a+n,c*o-r*s,c*s+r*o,0,c*o+r*s,l*o+n,l*s-r*a,0,c*s-r*o,l*s+r*a,i*s*s+n,0,0,0,0,1),this}makeScale(e,t,n){return this.set(e,0,0,0,0,t,0,0,0,0,n,0,0,0,0,1),this}makeShear(e,t,n,r,i,a){return this.set(1,n,i,0,e,1,a,0,t,r,1,0,0,0,0,1),this}compose(e,t,n){let r=this.elements,i=t._x,a=t._y,o=t._z,s=t._w,c=i+i,l=a+a,u=o+o,d=i*c,f=i*l,p=i*u,m=a*l,h=a*u,g=o*u,_=s*c,v=s*l,y=s*u,b=n.x,x=n.y,S=n.z;return r[0]=(1-(m+g))*b,r[1]=(f+y)*b,r[2]=(p-v)*b,r[3]=0,r[4]=(f-y)*x,r[5]=(1-(d+g))*x,r[6]=(h+_)*x,r[7]=0,r[8]=(p+v)*S,r[9]=(h-_)*S,r[10]=(1-(d+m))*S,r[11]=0,r[12]=e.x,r[13]=e.y,r[14]=e.z,r[15]=1,this}decompose(e,t,n){let r=this.elements;e.x=r[12],e.y=r[13],e.z=r[14];let i=this.determinantAffine();if(i===0)return n.set(1,1,1),t.identity(),this;let a=ea.set(r[0],r[1],r[2]).length(),o=ea.set(r[4],r[5],r[6]).length(),s=ea.set(r[8],r[9],r[10]).length();i<0&&(a=-a),ta.copy(this);let c=1/a,l=1/o,u=1/s;return ta.elements[0]*=c,ta.elements[1]*=c,ta.elements[2]*=c,ta.elements[4]*=l,ta.elements[5]*=l,ta.elements[6]*=l,ta.elements[8]*=u,ta.elements[9]*=u,ta.elements[10]*=u,t.setFromRotationMatrix(ta),n.x=a,n.y=o,n.z=s,this}makePerspective(e,t,n,r,i,a,o=_r,s=!1){let c=this.elements,l=2*i/(t-e),u=2*i/(n-r),d=(t+e)/(t-e),f=(n+r)/(n-r),p,m;if(s)p=i/(a-i),m=a*i/(a-i);else if(o===2e3)p=-(a+i)/(a-i),m=-2*a*i/(a-i);else if(o===2001)p=-a/(a-i),m=-a*i/(a-i);else throw Error(`THREE.Matrix4.makePerspective(): Invalid coordinate system: `+o);return c[0]=l,c[4]=0,c[8]=d,c[12]=0,c[1]=0,c[5]=u,c[9]=f,c[13]=0,c[2]=0,c[6]=0,c[10]=p,c[14]=m,c[3]=0,c[7]=0,c[11]=-1,c[15]=0,this}makeOrthographic(e,t,n,r,i,a,o=_r,s=!1){let c=this.elements,l=2/(t-e),u=2/(n-r),d=-(t+e)/(t-e),f=-(n+r)/(n-r),p,m;if(s)p=1/(a-i),m=a/(a-i);else if(o===2e3)p=-2/(a-i),m=-(a+i)/(a-i);else if(o===2001)p=-1/(a-i),m=-i/(a-i);else throw Error(`THREE.Matrix4.makeOrthographic(): Invalid coordinate system: `+o);return c[0]=l,c[4]=0,c[8]=0,c[12]=d,c[1]=0,c[5]=u,c[9]=0,c[13]=f,c[2]=0,c[6]=0,c[10]=p,c[14]=m,c[3]=0,c[7]=0,c[11]=0,c[15]=1,this}equals(e){let t=this.elements,n=e.elements;for(let e=0;e<16;e++)if(t[e]!==n[e])return!1;return!0}fromArray(e,t=0){for(let n=0;n<16;n++)this.elements[n]=e[n+t];return this}toArray(e=[],t=0){let n=this.elements;return e[t]=n[0],e[t+1]=n[1],e[t+2]=n[2],e[t+3]=n[3],e[t+4]=n[4],e[t+5]=n[5],e[t+6]=n[6],e[t+7]=n[7],e[t+8]=n[8],e[t+9]=n[9],e[t+10]=n[10],e[t+11]=n[11],e[t+12]=n[12],e[t+13]=n[13],e[t+14]=n[14],e[t+15]=n[15],e}},ea=new K,ta=new Ei,na=new K(0,0,0),ra=new K(1,1,1),ia=new K,aa=new K,oa=new K,sa=new Ei,ca=new ai,la=class e{constructor(t=0,n=0,r=0,i=e.DEFAULT_ORDER){this.isEuler=!0,this._x=t,this._y=n,this._z=r,this._order=i}get x(){return this._x}set x(e){this._x=e,this._onChangeCallback()}get y(){return this._y}set y(e){this._y=e,this._onChangeCallback()}get z(){return this._z}set z(e){this._z=e,this._onChangeCallback()}get order(){return this._order}set order(e){this._order=e,this._onChangeCallback()}set(e,t,n,r=this._order){return this._x=e,this._y=t,this._z=n,this._order=r,this._onChangeCallback(),this}clone(){return new this.constructor(this._x,this._y,this._z,this._order)}copy(e){return this._x=e._x,this._y=e._y,this._z=e._z,this._order=e._order,this._onChangeCallback(),this}setFromRotationMatrix(e,t=this._order,n=!0){let r=e.elements,i=r[0],a=r[4],o=r[8],s=r[1],c=r[5],l=r[9],u=r[2],d=r[6],f=r[10];switch(t){case`XYZ`:this._y=Math.asin(W(o,-1,1)),Math.abs(o)<.9999999?(this._x=Math.atan2(-l,f),this._z=Math.atan2(-a,i)):(this._x=Math.atan2(d,c),this._z=0);break;case`YXZ`:this._x=Math.asin(-W(l,-1,1)),Math.abs(l)<.9999999?(this._y=Math.atan2(o,f),this._z=Math.atan2(s,c)):(this._y=Math.atan2(-u,i),this._z=0);break;case`ZXY`:this._x=Math.asin(W(d,-1,1)),Math.abs(d)<.9999999?(this._y=Math.atan2(-u,f),this._z=Math.atan2(-a,c)):(this._y=0,this._z=Math.atan2(s,i));break;case`ZYX`:this._y=Math.asin(-W(u,-1,1)),Math.abs(u)<.9999999?(this._x=Math.atan2(d,f),this._z=Math.atan2(s,i)):(this._x=0,this._z=Math.atan2(-a,c));break;case`YZX`:this._z=Math.asin(W(s,-1,1)),Math.abs(s)<.9999999?(this._x=Math.atan2(-l,c),this._y=Math.atan2(-u,i)):(this._x=0,this._y=Math.atan2(o,f));break;case`XZY`:this._z=Math.asin(-W(a,-1,1)),Math.abs(a)<.9999999?(this._x=Math.atan2(d,c),this._y=Math.atan2(o,i)):(this._x=Math.atan2(-l,f),this._y=0);break;default:H(`Euler: .setFromRotationMatrix() encountered an unknown order: `+t)}return this._order=t,n===!0&&this._onChangeCallback(),this}setFromQuaternion(e,t,n){return sa.makeRotationFromQuaternion(e),this.setFromRotationMatrix(sa,t,n)}setFromVector3(e,t=this._order){return this.set(e.x,e.y,e.z,t)}reorder(e){return ca.setFromEuler(this),this.setFromQuaternion(ca,e)}equals(e){return e._x===this._x&&e._y===this._y&&e._z===this._z&&e._order===this._order}fromArray(e){return this._x=e[0],this._y=e[1],this._z=e[2],e[3]!==void 0&&(this._order=e[3]),this._onChangeCallback(),this}toArray(e=[],t=0){return e[t]=this._x,e[t+1]=this._y,e[t+2]=this._z,e[t+3]=this._order,e}_onChange(e){return this._onChangeCallback=e,this}_onChangeCallback(){}*[Symbol.iterator](){yield this._x,yield this._y,yield this._z,yield this._order}};la.DEFAULT_ORDER=`XYZ`;var ua=class{constructor(){this.mask=1}set(e){this.mask=1<<e>>>0}enable(e){this.mask|=1<<e}enableAll(){this.mask=-1}toggle(e){this.mask^=1<<e}disable(e){this.mask&=~(1<<e)}disableAll(){this.mask=0}test(e){return(this.mask&e.mask)!==0}isEnabled(e){return!!(this.mask&1<<e)}},da=0,fa=new K,pa=new ai,ma=new Ei,ha=new K,ga=new K,_a=new K,va=new ai,ya=new K(1,0,0),ba=new K(0,1,0),xa=new K(0,0,1),Sa={type:`added`},Ca={type:`removed`},wa={type:`childadded`,child:null},Ta={type:`childremoved`,child:null},Ea=!0,eo=!0,to=class e extends wr{constructor(){super(),this.isObject3D=!0,Object.defineProperty(this,"id",{value:da++}),this.uuid=ti(),this.name=``,this.type=`Object3D`,this.parent=null,this.children=[],this.up=e.DEFAULT_UP.clone();let t=new K,n=new la,r=new ai,i=new K(1,1,1);n._onChange(function(){r.setFromEuler(n,!1)}),r._onChange(function(){n.setFromQuaternion(r,void 0,!1)}),Object.defineProperties(this,{position:{configurable:!0,enumerable:!0,value:t},rotation:{configurable:!0,enumerable:!0,value:n},quaternion:{configurable:!0,enumerable:!0,value:r},scale:{configurable:!0,enumerable:!0,value:i},modelViewMatrix:{value:new Ei},normalMatrix:{value:new q}}),this.matrix=new Ei,this.matrixWorld=new Ei,this.matrixAutoUpdate=Ea,this.matrixWorldAutoUpdate=eo,this.matrixWorldNeedsUpdate=!1,this.layers=new ua,this.visible=!0,this.castShadow=!1,this.receiveShadow=!1,this.frustumCulled=!0,this.renderOrder=0,this.animations=[],this.customDepthMaterial=void 0,this.customDistanceMaterial=void 0,this.static=!1,this.userData={},this.pivot=null}onBeforeShadow(){}onAfterShadow(){}onBeforeRender(){}onAfterRender(){}applyMatrix4(e){this.matrixAutoUpdate&&this.updateMatrix(),this.matrix.premultiply(e),this.matrix.decompose(this.position,this.quaternion,this.scale),this.pivot!==null&&this.position.copy(this.pivot).applyMatrix4(this.matrix).sub(this.pivot)}applyQuaternion(e){return this.quaternion.premultiply(e),this}setRotationFromAxisAngle(e,t){this.quaternion.setFromAxisAngle(e,t)}setRotationFromEuler(e){this.quaternion.setFromEuler(e,!0)}setRotationFromMatrix(e){this.quaternion.setFromRotationMatrix(e)}setRotationFromQuaternion(e){this.quaternion.copy(e)}rotateOnAxis(e,t){return pa.setFromAxisAngle(e,t),this.quaternion.multiply(pa),this}rotateOnWorldAxis(e,t){return pa.setFromAxisAngle(e,t),this.quaternion.premultiply(pa),this}rotateX(e){return this.rotateOnAxis(ya,e)}rotateY(e){return this.rotateOnAxis(ba,e)}rotateZ(e){return this.rotateOnAxis(xa,e)}translateOnAxis(e,t){return fa.copy(e).applyQuaternion(this.quaternion),this.position.add(fa.multiplyScalar(t)),this}translateX(e){return this.translateOnAxis(ya,e)}translateY(e){return this.translateOnAxis(ba,e)}translateZ(e){return this.translateOnAxis(xa,e)}localToWorld(e){return this.updateWorldMatrix(!0,!1),e.applyMatrix4(this.matrixWorld)}worldToLocal(e){return this.updateWorldMatrix(!0,!1),e.applyMatrix4(ma.copy(this.matrixWorld).invert())}lookAt(e,t,n){e.isVector3?ha.copy(e):ha.set(e,t,n);let r=this.parent;this.updateWorldMatrix(!0,!1),ga.setFromMatrixPosition(this.matrixWorld),this.isCamera||this.isLight?ma.lookAt(ga,ha,this.up):ma.lookAt(ha,ga,this.up),this.quaternion.setFromRotationMatrix(ma),r&&(ma.extractRotation(r.matrixWorld),pa.setFromRotationMatrix(ma),this.quaternion.premultiply(pa.invert()))}add(e){if(arguments.length>1){for(let e=0;e<arguments.length;e++)this.add(arguments[e]);return this}return e===this?U(`Object3D.add: object can't be added as a child of itself.`,e):e&&e.isObject3D?(e.removeFromParent(),e.parent=this,this.children.push(e),e.dispatchEvent(Sa),wa.child=e,this.dispatchEvent(wa),wa.child=null):U(`Object3D.add: object not an instance of THREE.Object3D.`,e),this}remove(e){if(arguments.length>1){for(let e=0;e<arguments.length;e++)this.remove(arguments[e]);return this}let t=this.children.indexOf(e);return t!==-1&&(e.parent=null,this.children.splice(t,1),e.dispatchEvent(Ca),Ta.child=e,this.dispatchEvent(Ta),Ta.child=null),this}removeFromParent(){let e=this.parent;return e!==null&&e.remove(this),this}clear(){return this.remove(...this.children)}attach(e){return this.updateWorldMatrix(!0,!1),ma.copy(this.matrixWorld).invert(),e.parent!==null&&(e.parent.updateWorldMatrix(!0,!1),ma.multiply(e.parent.matrixWorld)),e.applyMatrix4(ma),e.removeFromParent(),e.parent=this,this.children.push(e),e.updateWorldMatrix(!1,!0),e.dispatchEvent(Sa),wa.child=e,this.dispatchEvent(wa),wa.child=null,this}getObjectById(e){return this.getObjectByProperty(`id`,e)}getObjectByName(e){return this.getObjectByProperty(`name`,e)}getObjectByProperty(e,t){if(this[e]===t)return this;for(let n=0,r=this.children.length;n<r;n++){let r=this.children[n].getObjectByProperty(e,t);if(r!==void 0)return r}}getObjectsByProperty(e,t,n=[]){this[e]===t&&n.push(this);let r=this.children;for(let i=0,a=r.length;i<a;i++)r[i].getObjectsByProperty(e,t,n);return n}getWorldPosition(e){return this.updateWorldMatrix(!0,!1),e.setFromMatrixPosition(this.matrixWorld)}getWorldQuaternion(e){return this.updateWorldMatrix(!0,!1),this.matrixWorld.decompose(ga,e,_a),e}getWorldScale(e){return this.updateWorldMatrix(!0,!1),this.matrixWorld.decompose(ga,va,e),e}getWorldDirection(e){this.updateWorldMatrix(!0,!1);let t=this.matrixWorld.elements;return e.set(t[8],t[9],t[10]).normalize()}raycast(){}intersectsFrustum(){return!0}traverse(e){e(this);let t=this.children;for(let n=0,r=t.length;n<r;n++)t[n].traverse(e)}traverseVisible(e){if(this.visible===!1)return;e(this);let t=this.children;for(let n=0,r=t.length;n<r;n++)t[n].traverseVisible(e)}traverseAncestors(e){let t=this.parent;t!==null&&(e(t),t.traverseAncestors(e))}updateMatrix(){this.matrix.compose(this.position,this.quaternion,this.scale);let e=this.pivot;if(e!==null){let t=e.x,n=e.y,r=e.z,i=this.matrix.elements;i[12]+=t-i[0]*t-i[4]*n-i[8]*r,i[13]+=n-i[1]*t-i[5]*n-i[9]*r,i[14]+=r-i[2]*t-i[6]*n-i[10]*r}this.matrixWorldNeedsUpdate=!0}updateMatrixWorld(e){this.matrixAutoUpdate&&this.updateMatrix(),(this.matrixWorldNeedsUpdate||e)&&(this.matrixWorldAutoUpdate===!0&&(this.parent===null?this.matrixWorld.copy(this.matrix):this.matrixWorld.multiplyMatrices(this.parent.matrixWorld,this.matrix)),this.matrixWorldNeedsUpdate=!1,e=!0);let t=this.children;for(let n=0,r=t.length;n<r;n++)t[n].updateMatrixWorld(e)}updateWorldMatrix(e,t,n=!1){let r=this.parent;if(e===!0&&r!==null&&r.updateWorldMatrix(!0,!1)===!0&&(n=!0),this.matrixAutoUpdate&&this.updateMatrix(),(this.matrixWorldNeedsUpdate||n)&&(this.matrixWorldAutoUpdate===!0&&(this.parent===null?this.matrixWorld.copy(this.matrix):this.matrixWorld.multiplyMatrices(this.parent.matrixWorld,this.matrix)),this.matrixWorldNeedsUpdate=!1,n=!0),t===!0){let e=this.children;for(let t=0,r=e.length;t<r;t++)e[t].updateWorldMatrix(!1,!0,n)}return n}toJSON(e){let t=e===void 0||typeof e==`string`,n={};t&&(e={geometries:{},materials:{},textures:{},images:{},shapes:{},skeletons:{},animations:{},nodes:{}},n.metadata={version:4.7,type:`Object`,generator:`Object3D.toJSON`});let r={};r.uuid=this.uuid,r.type=this.type,r.name=this.name,r.castShadow=this.castShadow,r.receiveShadow=this.receiveShadow,r.visible=this.visible,r.frustumCulled=this.frustumCulled,r.renderOrder=this.renderOrder,r.static=this.static,r.matrixAutoUpdate=this.matrixAutoUpdate,r.matrixWorldAutoUpdate=this.matrixWorldAutoUpdate,Object.keys(this.userData).length>0&&(r.userData=this.userData),r.layers=this.layers.mask,r.matrix=this.matrix.toArray(),r.up=this.up.toArray(),this.pivot!==null&&(r.pivot=this.pivot.toArray()),this.morphTargetDictionary!==void 0&&(r.morphTargetDictionary=Object.assign({},this.morphTargetDictionary)),this.morphTargetInfluences!==void 0&&(r.morphTargetInfluences=this.morphTargetInfluences.slice()),this.isMesh&&(r.count=this.count),this.isInstancedMesh&&(r.type=`InstancedMesh`,r.instanceMatrix=this.instanceMatrix.toJSON(),this.instanceColor!==null&&(r.instanceColor=this.instanceColor.toJSON()),this.morphTexture!==null&&(r.morphTexture=this.morphTexture.toJSON(e))),this.isBatchedMesh&&(r.type=`BatchedMesh`,r.perObjectFrustumCulled=this.perObjectFrustumCulled,r.sortObjects=this.sortObjects,r.drawRanges=this._drawRanges,r.reservedRanges=this._reservedRanges,r.geometryInfo=this._geometryInfo.map(e=>({...e,boundingBox:e.boundingBox?e.boundingBox.toJSON():void 0,boundingSphere:e.boundingSphere?e.boundingSphere.toJSON():void 0})),r.instanceInfo=this._instanceInfo.map(e=>({...e})),r.availableInstanceIds=this._availableInstanceIds.slice(),r.availableGeometryIds=this._availableGeometryIds.slice(),r.nextIndexStart=this._nextIndexStart,r.nextVertexStart=this._nextVertexStart,r.geometryCount=this._geometryCount,r.maxInstanceCount=this._maxInstanceCount,r.maxVertexCount=this._maxVertexCount,r.maxIndexCount=this._maxIndexCount,r.geometryInitialized=this._geometryInitialized,r.matricesTexture=this._matricesTexture.toJSON(e),r.indirectTexture=this._indirectTexture.toJSON(e),this._colorsTexture!==null&&(r.colorsTexture=this._colorsTexture.toJSON(e)),this.boundingSphere!==null&&(r.boundingSphere=this.boundingSphere.toJSON()),this.boundingBox!==null&&(r.boundingBox=this.boundingBox.toJSON()));function i(t,n){return t[n.uuid]===void 0&&(t[n.uuid]=n.toJSON(e)),n.uuid}if(this.isScene)this.background&&(this.background.isColor?r.background=this.background.toJSON():this.background.isTexture&&(r.background=this.background.toJSON(e).uuid)),this.environment&&this.environment.isTexture&&this.environment.isRenderTargetTexture!==!0&&(r.environment=this.environment.toJSON(e).uuid);else if(this.isMesh||this.isLine||this.isPoints){r.geometry=i(e.geometries,this.geometry);let t=this.geometry.parameters;if(t!==void 0&&t.shapes!==void 0){let n=t.shapes;if(Array.isArray(n))for(let t=0,r=n.length;t<r;t++){let r=n[t];i(e.shapes,r)}else i(e.shapes,n)}}if(this.isSkinnedMesh&&(r.bindMode=this.bindMode,r.bindMatrix=this.bindMatrix.toArray(),this.skeleton!==void 0&&(i(e.skeletons,this.skeleton),r.skeleton=this.skeleton.uuid)),this.material!==void 0){if(Array.isArray(this.material)){let t=[];for(let n=0,r=this.material.length;n<r;n++)t.push(i(e.materials,this.material[n]));r.material=t}else r.material=i(e.materials,this.material)}if(this.children.length>0){r.children=[];for(let t=0;t<this.children.length;t++)r.children.push(this.children[t].toJSON(e).object)}if(this.animations.length>0){r.animations=[];for(let t=0;t<this.animations.length;t++){let n=this.animations[t];r.animations.push(i(e.animations,n))}}if(t){let t=a(e.geometries),r=a(e.materials),i=a(e.textures),o=a(e.images),s=a(e.shapes),c=a(e.skeletons),l=a(e.animations),u=a(e.nodes);t.length>0&&(n.geometries=t),r.length>0&&(n.materials=r),i.length>0&&(n.textures=i),o.length>0&&(n.images=o),s.length>0&&(n.shapes=s),c.length>0&&(n.skeletons=c),l.length>0&&(n.animations=l),u.length>0&&(n.nodes=u)}return n.object=r,n;function a(e){let t=[];for(let n in e){let r=e[n];delete r.metadata,t.push(r)}return t}}clone(e){return new this.constructor().copy(this,e)}copy(e,t=!0){if(this.name=e.name,this.up.copy(e.up),this.position.copy(e.position),this.rotation.order=e.rotation.order,this.quaternion.copy(e.quaternion),this.scale.copy(e.scale),this.pivot=e.pivot===null?null:e.pivot.clone(),this.matrix.copy(e.matrix),this.matrixWorld.copy(e.matrixWorld),this.matrixAutoUpdate=e.matrixAutoUpdate,this.matrixWorldAutoUpdate=e.matrixWorldAutoUpdate,this.matrixWorldNeedsUpdate=e.matrixWorldNeedsUpdate,this.layers.mask=e.layers.mask,this.visible=e.visible,this.castShadow=e.castShadow,this.receiveShadow=e.receiveShadow,this.frustumCulled=e.frustumCulled,this.renderOrder=e.renderOrder,this.static=e.static,this.animations=e.animations.slice(),this.userData=JSON.parse(JSON.stringify(e.userData)),t===!0)for(let t=0;t<e.children.length;t++){let n=e.children[t];this.add(n.clone())}return this}dispose(){this.dispatchEvent({type:`dispose`})}static get DEFAULT_MATRIX_AUTO_UPDATE(){return Sr(`Object3D: "DEFAULT_MATRIX_AUTO_UPDATE" has been deprecated. Set "matrixAutoUpdate" per object instead.`),Ea}static set DEFAULT_MATRIX_AUTO_UPDATE(e){Sr(`Object3D: "DEFAULT_MATRIX_AUTO_UPDATE" has been deprecated. Set "matrixAutoUpdate" per object instead.`),Ea=e}static get DEFAULT_MATRIX_WORLD_AUTO_UPDATE(){return Sr(`Object3D: "DEFAULT_MATRIX_WORLD_AUTO_UPDATE" has been deprecated. Set "matrixWorldAutoUpdate" per object instead.`),eo}static set DEFAULT_MATRIX_WORLD_AUTO_UPDATE(e){Sr(`Object3D: "DEFAULT_MATRIX_WORLD_AUTO_UPDATE" has been deprecated. Set "matrixWorldAutoUpdate" per object instead.`),eo=e}};to.DEFAULT_UP=new K(0,1,0);var no=class extends to{constructor(){super(),this.isGroup=!0,this.type=`Group`}},ro={type:`move`},io=class{constructor(){this._targetRay=null,this._grip=null,this._hand=null}getHandSpace(){return this._hand===null&&(this._hand=new no,this._hand.matrixAutoUpdate=!1,this._hand.visible=!1,this._hand.joints={},this._hand.inputState={pinching:!1}),this._hand}getTargetRaySpace(){return this._targetRay===null&&(this._targetRay=new no,this._targetRay.matrixAutoUpdate=!1,this._targetRay.visible=!1,this._targetRay.hasLinearVelocity=!1,this._targetRay.linearVelocity=new K,this._targetRay.hasAngularVelocity=!1,this._targetRay.angularVelocity=new K),this._targetRay}getGripSpace(){return this._grip===null&&(this._grip=new no,this._grip.matrixAutoUpdate=!1,this._grip.visible=!1,this._grip.hasLinearVelocity=!1,this._grip.linearVelocity=new K,this._grip.hasAngularVelocity=!1,this._grip.angularVelocity=new K,this._grip.eventsEnabled=!1),this._grip}dispatchEvent(e){return this._targetRay!==null&&this._targetRay.dispatchEvent(e),this._grip!==null&&this._grip.dispatchEvent(e),this._hand!==null&&this._hand.dispatchEvent(e),this}connect(e){if(e&&e.hand){let t=this._hand;if(t)for(let n of e.hand.values())this._getHandJoint(t,n)}return this.dispatchEvent({type:`connected`,data:e}),this}disconnect(e){return this.dispatchEvent({type:`disconnected`,data:e}),this._targetRay!==null&&(this._targetRay.visible=!1),this._grip!==null&&(this._grip.visible=!1),this._hand!==null&&(this._hand.visible=!1),this}update(e,t,n){let r=null,i=null,a=null,o=this._targetRay,s=this._grip,c=this._hand;if(e&&t.session.visibilityState!==`visible-blurred`){if(c&&e.hand){a=!0;for(let r of e.hand.values()){let e=t.getJointPose(r,n),i=this._getHandJoint(c,r);e!==null&&(i.matrix.fromArray(e.transform.matrix),i.matrix.decompose(i.position,i.quaternion,i.scale),i.matrixWorldNeedsUpdate=!0,i.jointRadius=e.radius),i.visible=e!==null}let r=c.joints[`index-finger-tip`],i=c.joints[`thumb-tip`],o=r.position.distanceTo(i.position);c.inputState.pinching&&o>.025?(c.inputState.pinching=!1,this.dispatchEvent({type:`pinchend`,handedness:e.handedness,target:this})):!c.inputState.pinching&&o<=.015&&(c.inputState.pinching=!0,this.dispatchEvent({type:`pinchstart`,handedness:e.handedness,target:this}))}else s!==null&&e.gripSpace&&(i=t.getPose(e.gripSpace,n))!==null&&(s.matrix.fromArray(i.transform.matrix),s.matrix.decompose(s.position,s.quaternion,s.scale),s.matrixWorldNeedsUpdate=!0,i.linearVelocity?(s.hasLinearVelocity=!0,s.linearVelocity.copy(i.linearVelocity)):s.hasLinearVelocity=!1,i.angularVelocity?(s.hasAngularVelocity=!0,s.angularVelocity.copy(i.angularVelocity)):s.hasAngularVelocity=!1,s.eventsEnabled&&s.dispatchEvent({type:`gripUpdated`,data:e,target:this}));o!==null&&((r=t.getPose(e.targetRaySpace,n))===null&&i!==null&&(r=i),r!==null&&(o.matrix.fromArray(r.transform.matrix),o.matrix.decompose(o.position,o.quaternion,o.scale),o.matrixWorldNeedsUpdate=!0,r.linearVelocity?(o.hasLinearVelocity=!0,o.linearVelocity.copy(r.linearVelocity)):o.hasLinearVelocity=!1,r.angularVelocity?(o.hasAngularVelocity=!0,o.angularVelocity.copy(r.angularVelocity)):o.hasAngularVelocity=!1,this.dispatchEvent(ro)))}return o!==null&&(o.visible=r!==null),s!==null&&(s.visible=i!==null),c!==null&&(c.visible=a!==null),this}_getHandJoint(e,t){if(e.joints[t.jointName]===void 0){let n=new no;n.matrixAutoUpdate=!1,n.visible=!1,e.joints[t.jointName]=n,e.add(n)}return e.joints[t.jointName]}},ao={aliceblue:0xf0f8ff,antiquewhite:0xfaebd7,aqua:65535,aquamarine:8388564,azure:0xf0ffff,beige:0xf5f5dc,bisque:0xffe4c4,black:0,blanchedalmond:0xffebcd,blue:255,blueviolet:9055202,brown:0xa52a2a,burlywood:0xdeb887,cadetblue:6266528,chartreuse:8388352,chocolate:0xd2691e,coral:0xff7f50,cornflowerblue:6591981,cornsilk:0xfff8dc,crimson:0xdc143c,cyan:65535,darkblue:139,darkcyan:35723,darkgoldenrod:0xb8860b,darkgray:0xa9a9a9,darkgreen:25600,darkgrey:0xa9a9a9,darkkhaki:0xbdb76b,darkmagenta:9109643,darkolivegreen:5597999,darkorange:0xff8c00,darkorchid:0x9932cc,darkred:9109504,darksalmon:0xe9967a,darkseagreen:9419919,darkslateblue:4734347,darkslategray:3100495,darkslategrey:3100495,darkturquoise:52945,darkviolet:9699539,deeppink:0xff1493,deepskyblue:49151,dimgray:6908265,dimgrey:6908265,dodgerblue:2003199,firebrick:0xb22222,floralwhite:0xfffaf0,forestgreen:2263842,fuchsia:0xff00ff,gainsboro:0xdcdcdc,ghostwhite:0xf8f8ff,gold:0xffd700,goldenrod:0xdaa520,gray:8421504,green:32768,greenyellow:0xadff2f,grey:8421504,honeydew:0xf0fff0,hotpink:0xff69b4,indianred:0xcd5c5c,indigo:4915330,ivory:0xfffff0,khaki:0xf0e68c,lavender:0xe6e6fa,lavenderblush:0xfff0f5,lawngreen:8190976,lemonchiffon:0xfffacd,lightblue:0xadd8e6,lightcoral:0xf08080,lightcyan:0xe0ffff,lightgoldenrodyellow:0xfafad2,lightgray:0xd3d3d3,lightgreen:9498256,lightgrey:0xd3d3d3,lightpink:0xffb6c1,lightsalmon:0xffa07a,lightseagreen:2142890,lightskyblue:8900346,lightslategray:7833753,lightslategrey:7833753,lightsteelblue:0xb0c4de,lightyellow:0xffffe0,lime:65280,limegreen:3329330,linen:0xfaf0e6,magenta:0xff00ff,maroon:8388608,mediumaquamarine:6737322,mediumblue:205,mediumorchid:0xba55d3,mediumpurple:9662683,mediumseagreen:3978097,mediumslateblue:8087790,mediumspringgreen:64154,mediumturquoise:4772300,mediumvioletred:0xc71585,midnightblue:1644912,mintcream:0xf5fffa,mistyrose:0xffe4e1,moccasin:0xffe4b5,navajowhite:0xffdead,navy:128,oldlace:0xfdf5e6,olive:8421376,olivedrab:7048739,orange:0xffa500,orangered:0xff4500,orchid:0xda70d6,palegoldenrod:0xeee8aa,palegreen:0x98fb98,paleturquoise:0xafeeee,palevioletred:0xdb7093,papayawhip:0xffefd5,peachpuff:0xffdab9,peru:0xcd853f,pink:0xffc0cb,plum:0xdda0dd,powderblue:0xb0e0e6,purple:8388736,rebeccapurple:6697881,red:0xff0000,rosybrown:0xbc8f8f,royalblue:4286945,saddlebrown:9127187,salmon:0xfa8072,sandybrown:0xf4a460,seagreen:3050327,seashell:0xfff5ee,sienna:0xa0522d,silver:0xc0c0c0,skyblue:8900331,slateblue:6970061,slategray:7372944,slategrey:7372944,snow:0xfffafa,springgreen:65407,steelblue:4620980,tan:0xd2b48c,teal:32896,thistle:0xd8bfd8,tomato:0xff6347,turquoise:4251856,violet:0xee82ee,wheat:0xf5deb3,white:0xffffff,whitesmoke:0xf5f5f5,yellow:0xffff00,yellowgreen:0x9acd32},oo={h:0,s:0,l:0},so={h:0,s:0,l:0};function co(e,t,n){return n<0&&(n+=1),n>1&&--n,n<1/6?e+(t-e)*6*n:n<.5?t:n<2/3?e+(t-e)*6*(2/3-n):e}var Y=class{constructor(e,t,n){return this.isColor=!0,this.r=1,this.g=1,this.b=1,this.set(e,t,n)}set(e,t,n){return t===void 0&&n===void 0?e&&e.isColor?this.copy(e):typeof e==`number`?this.setHex(e):typeof e==`string`&&this.setStyle(e):this.setRGB(e,t,n),this}setScalar(e){return this.r=e,this.g=e,this.b=e,this}setHex(e,t=lr){return e=Math.floor(e),this.r=(e>>16&255)/255,this.g=(e>>8&255)/255,this.b=(e&255)/255,J.colorSpaceToWorking(this,t),this}setRGB(e,t,n,r=J.workingColorSpace){return this.r=e,this.g=t,this.b=n,J.colorSpaceToWorking(this,r),this}setHSL(e,t,n,r=J.workingColorSpace){if(e=function(e,t){return(e%t+t)%t}(e,1),t=W(t,0,1),n=W(n,0,1),t===0)this.r=this.g=this.b=n;else{let r=n<=.5?n*(1+t):n+t-n*t,i=2*n-r;this.r=co(i,r,e+1/3),this.g=co(i,r,e),this.b=co(i,r,e-1/3)}return J.colorSpaceToWorking(this,r),this}setStyle(e,t=lr){function n(t){t!==void 0&&parseFloat(t)<1&&H(`Color: Alpha component of `+e+` will be ignored.`)}let r;if(r=/^(\w+)\(([^\)]*)\)/.exec(e)){let i,a=r[1],o=r[2];switch(a){case`rgb`:case`rgba`:if(i=/^\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*(?:,\s*(\d+(?:\.\d+)?|\.\d+)\s*)?$/.exec(o))return n(i[4]),this.setRGB(Math.min(255,parseInt(i[1],10))/255,Math.min(255,parseInt(i[2],10))/255,Math.min(255,parseInt(i[3],10))/255,t);if(i=/^\s*(\d+(?:\.\d+)?|\.\d+)\%\s*,\s*(\d+(?:\.\d+)?|\.\d+)\%\s*,\s*(\d+(?:\.\d+)?|\.\d+)\%\s*(?:,\s*(\d+(?:\.\d+)?|\.\d+)\s*)?$/.exec(o))return n(i[4]),this.setRGB(Math.min(100,parseFloat(i[1]))/100,Math.min(100,parseFloat(i[2]))/100,Math.min(100,parseFloat(i[3]))/100,t);break;case`hsl`:case`hsla`:if(i=/^\s*([+-]?(?:\d+(?:\.\d+)?|\.\d+))\s*,\s*(\d+(?:\.\d+)?|\.\d+)\%\s*,\s*(\d+(?:\.\d+)?|\.\d+)\%\s*(?:,\s*(\d+(?:\.\d+)?|\.\d+)\s*)?$/.exec(o))return n(i[4]),this.setHSL(parseFloat(i[1])/360,parseFloat(i[2])/100,parseFloat(i[3])/100,t);break;default:H(`Color: Unknown color model `+e)}}else if(r=/^\#([A-Fa-f\d]+)$/.exec(e)){let n=r[1],i=n.length;if(i===3)return this.setRGB(parseInt(n.charAt(0),16)/15,parseInt(n.charAt(1),16)/15,parseInt(n.charAt(2),16)/15,t);if(i===6)return this.setHex(parseInt(n,16),t);H(`Color: Invalid hex color `+e)}else if(e&&e.length>0)return this.setColorName(e,t);return this}setColorName(e,t=lr){let n=ao[e.toLowerCase()];return n===void 0?H(`Color: Unknown color `+e):this.setHex(n,t),this}clone(){return new this.constructor(this.r,this.g,this.b)}copy(e){return this.r=e.r,this.g=e.g,this.b=e.b,this}copySRGBToLinear(e){return this.r=di(e.r),this.g=di(e.g),this.b=di(e.b),this}copyLinearToSRGB(e){return this.r=fi(e.r),this.g=fi(e.g),this.b=fi(e.b),this}convertSRGBToLinear(){return this.copySRGBToLinear(this),this}convertLinearToSRGB(){return this.copyLinearToSRGB(this),this}getHex(e=lr){return J.workingToColorSpace(lo.copy(this),e),Math.round(W(lo.r*255,0,255))*65536+Math.round(W(lo.g*255,0,255))*256+Math.round(W(lo.b*255,0,255))}getHexString(e=lr){return(`000000`+this.getHex(e).toString(16)).slice(-6)}getHSL(e,t=J.workingColorSpace){J.workingToColorSpace(lo.copy(this),t);let n=lo.r,r=lo.g,i=lo.b,a=Math.max(n,r,i),o=Math.min(n,r,i),s,c,l=(o+a)/2;if(o===a)c=s=0;else{let e=a-o;switch(c=l<=.5?e/(a+o):e/(2-a-o),a){case n:s=(r-i)/e+(r<i?6:0);break;case r:s=(i-n)/e+2;break;case i:s=(n-r)/e+4}s/=6}return e.h=s,e.s=c,e.l=l,e}getRGB(e,t=J.workingColorSpace){return J.workingToColorSpace(lo.copy(this),t),e.r=lo.r,e.g=lo.g,e.b=lo.b,e}getStyle(e=lr){J.workingToColorSpace(lo.copy(this),e);let t=lo.r,n=lo.g,r=lo.b;return e===`srgb`?`rgb(${Math.round(t*255)},${Math.round(n*255)},${Math.round(r*255)})`:`color(${e} ${t.toFixed(3)} ${n.toFixed(3)} ${r.toFixed(3)})`}offsetHSL(e,t,n){return this.getHSL(oo),this.setHSL(oo.h+e,oo.s+t,oo.l+n)}add(e){return this.r+=e.r,this.g+=e.g,this.b+=e.b,this}addColors(e,t){return this.r=e.r+t.r,this.g=e.g+t.g,this.b=e.b+t.b,this}addScalar(e){return this.r+=e,this.g+=e,this.b+=e,this}sub(e){return this.r=Math.max(0,this.r-e.r),this.g=Math.max(0,this.g-e.g),this.b=Math.max(0,this.b-e.b),this}multiply(e){return this.r*=e.r,this.g*=e.g,this.b*=e.b,this}multiplyScalar(e){return this.r*=e,this.g*=e,this.b*=e,this}lerp(e,t){return this.r+=(e.r-this.r)*t,this.g+=(e.g-this.g)*t,this.b+=(e.b-this.b)*t,this}lerpColors(e,t,n){return this.r=e.r+(t.r-e.r)*n,this.g=e.g+(t.g-e.g)*n,this.b=e.b+(t.b-e.b)*n,this}lerpHSL(e,t){this.getHSL(oo),e.getHSL(so),oo.s===0&&(oo.h=so.h),so.s===0&&(so.h=oo.h);let n=ni(oo.h,so.h,t),r=ni(oo.s,so.s,t),i=ni(oo.l,so.l,t);return this.setHSL(n,r,i),this}setFromVector3(e){return this.r=e.x,this.g=e.y,this.b=e.z,this}applyMatrix3(e){let t=this.r,n=this.g,r=this.b,i=e.elements;return this.r=i[0]*t+i[3]*n+i[6]*r,this.g=i[1]*t+i[4]*n+i[7]*r,this.b=i[2]*t+i[5]*n+i[8]*r,this}equals(e){return e.r===this.r&&e.g===this.g&&e.b===this.b}fromArray(e,t=0){return this.r=e[t],this.g=e[t+1],this.b=e[t+2],this}toArray(e=[],t=0){return e[t]=this.r,e[t+1]=this.g,e[t+2]=this.b,e}fromBufferAttribute(e,t){return this.r=e.getX(t),this.g=e.getY(t),this.b=e.getZ(t),this}toJSON(){return this.getHex()}*[Symbol.iterator](){yield this.r,yield this.g,yield this.b}},lo=new Y;Y.NAMES=ao;var uo=class extends to{constructor(){super(),this.isScene=!0,this.type=`Scene`,this.background=null,this.environment=null,this.fog=null,this.backgroundBlurriness=0,this.backgroundIntensity=1,this.backgroundRotation=new la,this.environmentIntensity=1,this.environmentRotation=new la,this.overrideMaterial=null,typeof __THREE_DEVTOOLS__<`u`&&__THREE_DEVTOOLS__.dispatchEvent(new CustomEvent(`observe`,{detail:this}))}copy(e,t){return super.copy(e,t),this.background=e.background===null?null:e.background.clone(),this.environment=e.environment===null?null:e.environment.clone(),this.fog=e.fog===null?null:e.fog.clone(),this.backgroundBlurriness=e.backgroundBlurriness,this.backgroundIntensity=e.backgroundIntensity,this.backgroundRotation.copy(e.backgroundRotation),this.environmentIntensity=e.environmentIntensity,this.environmentRotation.copy(e.environmentRotation),this.overrideMaterial=e.overrideMaterial===null?null:e.overrideMaterial.clone(),this.matrixAutoUpdate=e.matrixAutoUpdate,this}toJSON(e){let t=super.toJSON(e);return this.fog!==null&&(t.object.fog=this.fog.toJSON()),t.object.backgroundBlurriness=this.backgroundBlurriness,t.object.backgroundIntensity=this.backgroundIntensity,t.object.backgroundRotation=this.backgroundRotation.toArray(),t.object.environmentIntensity=this.environmentIntensity,t.object.environmentRotation=this.environmentRotation.toArray(),t}},fo=new K,po=new K,mo=new K,ho=new K,go=new K,_o=new K,vo=new K,yo=new K,bo=new K,xo=new K,So=new xi,Co=new xi,wo=new xi,To=class e{constructor(e=new K,t=new K,n=new K){this.a=e,this.b=t,this.c=n}static getNormal(e,t,n,r){r.subVectors(n,t),fo.subVectors(e,t),r.cross(fo);let i=r.lengthSq();return i>0?r.multiplyScalar(1/Math.sqrt(i)):r.set(0,0,0)}static getBarycoord(e,t,n,r,i){fo.subVectors(r,t),po.subVectors(n,t),mo.subVectors(e,t);let a=fo.dot(fo),o=fo.dot(po),s=fo.dot(mo),c=po.dot(po),l=po.dot(mo),u=a*c-o*o;if(u===0)return i.set(0,0,0),null;let d=1/u,f=(c*s-o*l)*d,p=(a*l-o*s)*d;return i.set(1-f-p,p,f)}static containsPoint(e,t,n,r){return this.getBarycoord(e,t,n,r,ho)!==null&&ho.x>=0&&ho.y>=0&&ho.x+ho.y<=1}static getInterpolation(e,t,n,r,i,a,o,s){return this.getBarycoord(e,t,n,r,ho)===null?(s.x=0,s.y=0,`z`in s&&(s.z=0),`w`in s&&(s.w=0),null):(s.setScalar(0),s.addScaledVector(i,ho.x),s.addScaledVector(a,ho.y),s.addScaledVector(o,ho.z),s)}static getInterpolatedAttribute(e,t,n,r,i,a){return So.setScalar(0),Co.setScalar(0),wo.setScalar(0),So.fromBufferAttribute(e,t),Co.fromBufferAttribute(e,n),wo.fromBufferAttribute(e,r),a.setScalar(0),a.addScaledVector(So,i.x),a.addScaledVector(Co,i.y),a.addScaledVector(wo,i.z),a}static isFrontFacing(e,t,n,r){return fo.subVectors(n,t),po.subVectors(e,t),fo.cross(po).dot(r)<0}set(e,t,n){return this.a.copy(e),this.b.copy(t),this.c.copy(n),this}setFromPointsAndIndices(e,t,n,r){return this.a.copy(e[t]),this.b.copy(e[n]),this.c.copy(e[r]),this}setFromAttributeAndIndices(e,t,n,r){return this.a.fromBufferAttribute(e,t),this.b.fromBufferAttribute(e,n),this.c.fromBufferAttribute(e,r),this}clone(){return new this.constructor().copy(this)}copy(e){return this.a.copy(e.a),this.b.copy(e.b),this.c.copy(e.c),this}getArea(){return fo.subVectors(this.c,this.b),po.subVectors(this.a,this.b),fo.cross(po).length()*.5}getMidpoint(e){return e.addVectors(this.a,this.b).add(this.c).multiplyScalar(1/3)}getNormal(t){return e.getNormal(this.a,this.b,this.c,t)}getPlane(e){return e.setFromCoplanarPoints(this.a,this.b,this.c)}getBarycoord(t,n){return e.getBarycoord(t,this.a,this.b,this.c,n)}getInterpolation(t,n,r,i,a){return e.getInterpolation(t,this.a,this.b,this.c,n,r,i,a)}containsPoint(t){return e.containsPoint(t,this.a,this.b,this.c)}isFrontFacing(t){return e.isFrontFacing(this.a,this.b,this.c,t)}intersectsBox(e){return e.intersectsTriangle(this)}closestPointToPoint(e,t){let n=this.a,r=this.b,i=this.c,a,o;go.subVectors(r,n),_o.subVectors(i,n),yo.subVectors(e,n);let s=go.dot(yo),c=_o.dot(yo);if(s<=0&&c<=0)return t.copy(n);bo.subVectors(e,r);let l=go.dot(bo),u=_o.dot(bo);if(l>=0&&u<=l)return t.copy(r);let d=s*u-l*c;if(d<=0&&s>=0&&l<=0&&s-l>0)return a=s/(s-l),t.copy(n).addScaledVector(go,a);xo.subVectors(e,i);let f=go.dot(xo),p=_o.dot(xo);if(p>=0&&f<=p)return t.copy(i);let m=f*c-s*p;if(m<=0&&c>=0&&p<=0)return o=c/(c-p),t.copy(n).addScaledVector(_o,o);let h=l*p-f*u;if(h<=0&&u-l>=0&&f-p>=0)return vo.subVectors(i,r),o=(u-l)/(u-l+(f-p)),t.copy(r).addScaledVector(vo,o);let g=1/(h+m+d);return a=m*g,o=d*g,t.copy(n).addScaledVector(go,a).addScaledVector(_o,o)}equals(e){return e.a.equals(this.a)&&e.b.equals(this.b)&&e.c.equals(this.c)}},Eo=class{constructor(e=new K(1/0,1/0,1/0),t=new K(-1/0,-1/0,-1/0)){this.isBox3=!0,this.min=e,this.max=t}set(e,t){return this.min.copy(e),this.max.copy(t),this}setFromArray(e){this.makeEmpty();for(let t=0,n=e.length;t<n;t+=3)this.expandByPoint(ts.fromArray(e,t));return this}setFromBufferAttribute(e){this.makeEmpty();for(let t=0,n=e.count;t<n;t++)this.expandByPoint(ts.fromBufferAttribute(e,t));return this}setFromPoints(e){this.makeEmpty();for(let t=0,n=e.length;t<n;t++)this.expandByPoint(e[t]);return this}setFromCenterAndSize(e,t){let n=ts.copy(t).multiplyScalar(.5);return this.min.copy(e).sub(n),this.max.copy(e).add(n),this}setFromObject(e,t=!1){return this.makeEmpty(),this.expandByObject(e,t)}clone(){return new this.constructor().copy(this)}copy(e){return this.min.copy(e.min),this.max.copy(e.max),this}makeEmpty(){return this.min.x=this.min.y=this.min.z=1/0,this.max.x=this.max.y=this.max.z=-1/0,this}isEmpty(){return this.max.x<this.min.x||this.max.y<this.min.y||this.max.z<this.min.z}getCenter(e){return this.isEmpty()?e.set(0,0,0):e.addVectors(this.min,this.max).multiplyScalar(.5)}getSize(e){return this.isEmpty()?e.set(0,0,0):e.subVectors(this.max,this.min)}expandByPoint(e){return this.min.min(e),this.max.max(e),this}expandByVector(e){return this.min.sub(e),this.max.add(e),this}expandByScalar(e){return this.min.addScalar(-e),this.max.addScalar(e),this}expandByObject(e,t=!1){e.updateWorldMatrix(!1,!1);let n=e.geometry;if(n!==void 0){let r=n.getAttribute(`position`);if(t===!0&&r!==void 0&&e.isInstancedMesh!==!0&&e.isBatchedMesh!==!0)for(let t=0,n=r.count;t<n;t++)e.isMesh===!0?e.getVertexPosition(t,ts):ts.fromBufferAttribute(r,t),ts.applyMatrix4(e.matrixWorld),this.expandByPoint(ts);else e.boundingBox===void 0?(n.boundingBox===null&&n.computeBoundingBox(),ns.copy(n.boundingBox)):(e.boundingBox===null&&e.computeBoundingBox(),ns.copy(e.boundingBox)),ns.applyMatrix4(e.matrixWorld),this.union(ns)}let r=e.children;for(let e=0,n=r.length;e<n;e++)this.expandByObject(r[e],t);return this}containsPoint(e){return e.x>=this.min.x&&e.x<=this.max.x&&e.y>=this.min.y&&e.y<=this.max.y&&e.z>=this.min.z&&e.z<=this.max.z}containsBox(e){return this.min.x<=e.min.x&&e.max.x<=this.max.x&&this.min.y<=e.min.y&&e.max.y<=this.max.y&&this.min.z<=e.min.z&&e.max.z<=this.max.z}getParameter(e,t){return t.set((e.x-this.min.x)/(this.max.x-this.min.x),(e.y-this.min.y)/(this.max.y-this.min.y),(e.z-this.min.z)/(this.max.z-this.min.z))}intersectsBox(e){return e.max.x>=this.min.x&&e.min.x<=this.max.x&&e.max.y>=this.min.y&&e.min.y<=this.max.y&&e.max.z>=this.min.z&&e.min.z<=this.max.z}intersectsSphere(e){return!e.isEmpty()&&(this.clampPoint(e.center,ts),ts.distanceToSquared(e.center)<=e.radius*e.radius)}intersectsPlane(e){let t,n;return e.normal.x>0?(t=e.normal.x*this.min.x,n=e.normal.x*this.max.x):(t=e.normal.x*this.max.x,n=e.normal.x*this.min.x),e.normal.y>0?(t+=e.normal.y*this.min.y,n+=e.normal.y*this.max.y):(t+=e.normal.y*this.max.y,n+=e.normal.y*this.min.y),e.normal.z>0?(t+=e.normal.z*this.min.z,n+=e.normal.z*this.max.z):(t+=e.normal.z*this.max.z,n+=e.normal.z*this.min.z),t<=-e.constant&&n>=-e.constant}intersectsTriangle(e){if(this.isEmpty()||(this.getCenter(ls),us.subVectors(this.max,ls),rs.subVectors(e.a,ls),is.subVectors(e.b,ls),as.subVectors(e.c,ls),!ms(ps,rs,is,as,us)))return!1;os.subVectors(is,rs),ss.subVectors(as,is),cs.subVectors(rs,as);let t=[0,-os.z,os.y,0,-ss.z,ss.y,0,-cs.z,cs.y,os.z,0,-os.x,ss.z,0,-ss.x,cs.z,0,-cs.x,-os.y,os.x,0,-ss.y,ss.x,0,-cs.y,cs.x,0];return ms(t,rs,is,as,us)?(ds.crossVectors(os,ss),t=[ds.x,ds.y,ds.z],ms(t,rs,is,as,us)):!1}clampPoint(e,t){return t.copy(e).clamp(this.min,this.max)}distanceToPoint(e){return this.clampPoint(e,ts).distanceTo(e)}getBoundingSphere(e){return this.isEmpty()?e.makeEmpty():(this.getCenter(e.center),e.radius=this.getSize(ts).length()*.5),e}intersect(e){return this.min.max(e.min),this.max.min(e.max),this.isEmpty()&&this.makeEmpty(),this}union(e){return this.min.min(e.min),this.max.max(e.max),this}applyMatrix4(e){return this.isEmpty()||(es[0].set(this.min.x,this.min.y,this.min.z).applyMatrix4(e),es[1].set(this.min.x,this.min.y,this.max.z).applyMatrix4(e),es[2].set(this.min.x,this.max.y,this.min.z).applyMatrix4(e),es[3].set(this.min.x,this.max.y,this.max.z).applyMatrix4(e),es[4].set(this.max.x,this.min.y,this.min.z).applyMatrix4(e),es[5].set(this.max.x,this.min.y,this.max.z).applyMatrix4(e),es[6].set(this.max.x,this.max.y,this.min.z).applyMatrix4(e),es[7].set(this.max.x,this.max.y,this.max.z).applyMatrix4(e),this.setFromPoints(es)),this}translate(e){return this.min.add(e),this.max.add(e),this}equals(e){return e.min.equals(this.min)&&e.max.equals(this.max)}toJSON(){return{min:this.min.toArray(),max:this.max.toArray()}}fromJSON(e){return this.min.fromArray(e.min),this.max.fromArray(e.max),this}},es=[new K,new K,new K,new K,new K,new K,new K,new K],ts=new K,ns=new Eo,rs=new K,is=new K,as=new K,os=new K,ss=new K,cs=new K,ls=new K,us=new K,ds=new K,fs=new K,ps=[1,0,0,0,1,0,0,0,1];function ms(e,t,n,r,i){for(let a=0,o=e.length-3;a<=o;a+=3){fs.fromArray(e,a);let o=i.x*Math.abs(fs.x)+i.y*Math.abs(fs.y)+i.z*Math.abs(fs.z),s=t.dot(fs),c=n.dot(fs),l=r.dot(fs);if(Math.max(-Math.max(s,c,l),Math.min(s,c,l))>o)return!1}return!0}var hs=new K,gs=new G,_s=0,vs=class extends wr{constructor(e,t,n=!1){if(super(),Array.isArray(e))throw TypeError(`THREE.BufferAttribute: array should be a Typed Array.`);this.isBufferAttribute=!0,Object.defineProperty(this,"id",{value:_s++}),this.name=``,this.array=e,this.itemSize=t,this.count=e===void 0?0:e.length/t,this.normalized=n,this.usage=mr,this.updateRanges=[],this.gpuType=rt,this.version=0,this._normalizationScale=e===void 0?void 0:ii(e)}onUploadCallback(){}set needsUpdate(e){e===!0&&this.version++}setUsage(e){return this.usage=e,this}addUpdateRange(e,t){this.updateRanges.push({start:e,count:t})}clearUpdateRanges(){this.updateRanges.length=0}copy(e){return this.name=e.name,this.array=new e.array.constructor(e.array),this.itemSize=e.itemSize,this.count=e.count,this.normalized=e.normalized,this.usage=e.usage,this.gpuType=e.gpuType,this._normalizationScale=e._normalizationScale,this}copyAt(e,t,n){e*=this.itemSize,n*=t.itemSize;for(let r=0,i=this.itemSize;r<i;r++)this.array[e+r]=t.array[n+r];return this}copyArray(e){return this.array.set(e),this}applyMatrix3(e){if(this.itemSize===2)for(let t=0,n=this.count;t<n;t++)gs.fromBufferAttribute(this,t),gs.applyMatrix3(e),this.setXY(t,gs.x,gs.y);else if(this.itemSize===3)for(let t=0,n=this.count;t<n;t++)hs.fromBufferAttribute(this,t),hs.applyMatrix3(e),this.setXYZ(t,hs.x,hs.y,hs.z);return this}applyMatrix4(e){for(let t=0,n=this.count;t<n;t++)hs.fromBufferAttribute(this,t),hs.applyMatrix4(e),this.setXYZ(t,hs.x,hs.y,hs.z);return this}applyNormalMatrix(e){for(let t=0,n=this.count;t<n;t++)hs.fromBufferAttribute(this,t),hs.applyNormalMatrix(e),this.setXYZ(t,hs.x,hs.y,hs.z);return this}transformDirection(e){for(let t=0,n=this.count;t<n;t++)hs.fromBufferAttribute(this,t),hs.transformDirection(e),this.setXYZ(t,hs.x,hs.y,hs.z);return this}set(e,t=0){return this.array.set(e,t),this}getComponent(e,t){let n=this.array[e*this.itemSize+t];return this.normalized&&(n=this._denormalize(n)),n}setComponent(e,t,n){return this.normalized&&(n=this._normalize(n)),this.array[e*this.itemSize+t]=n,this}getX(e){let t=this.array[e*this.itemSize];return this.normalized&&(t=this._denormalize(t)),t}setX(e,t){return this.normalized&&(t=this._normalize(t)),this.array[e*this.itemSize]=t,this}getY(e){let t=this.array[e*this.itemSize+1];return this.normalized&&(t=this._denormalize(t)),t}setY(e,t){return this.normalized&&(t=this._normalize(t)),this.array[e*this.itemSize+1]=t,this}getZ(e){let t=this.array[e*this.itemSize+2];return this.normalized&&(t=this._denormalize(t)),t}setZ(e,t){return this.normalized&&(t=this._normalize(t)),this.array[e*this.itemSize+2]=t,this}getW(e){let t=this.array[e*this.itemSize+3];return this.normalized&&(t=this._denormalize(t)),t}setW(e,t){return this.normalized&&(t=this._normalize(t)),this.array[e*this.itemSize+3]=t,this}setXY(e,t,n){return e*=this.itemSize,this.normalized&&(t=this._normalize(t),n=this._normalize(n)),this.array[e+0]=t,this.array[e+1]=n,this}setXYZ(e,t,n,r){return e*=this.itemSize,this.normalized&&(t=this._normalize(t),n=this._normalize(n),r=this._normalize(r)),this.array[e+0]=t,this.array[e+1]=n,this.array[e+2]=r,this}setXYZW(e,t,n,r,i){return e*=this.itemSize,this.normalized&&(t=this._normalize(t),n=this._normalize(n),r=this._normalize(r),i=this._normalize(i)),this.array[e+0]=t,this.array[e+1]=n,this.array[e+2]=r,this.array[e+3]=i,this}onUpload(e){return this.onUploadCallback=e,this}clone(){return new this.constructor(this.array,this.itemSize).copy(this)}toJSON(){let e={itemSize:this.itemSize,type:this.array.constructor.name,array:Array.from(this.array),normalized:this.normalized};return e.name=this.name,e.usage=this.usage,e.gpuType=this.gpuType,e}dispose(){this.dispatchEvent({type:`dispose`})}_denormalize(e){let t=this._normalizationScale;return t===void 0?function(e,t){if(t.constructor===Float32Array||typeof Float16Array<`u`&&t.constructor===Float16Array)return e;let n=ii(t);if(n===void 0)throw Error(`THREE.MathUtils: Invalid component type.`);return Math.max(e/n,-1)}(e,this.array):Math.max(e/t,-1)}_normalize(e){let t=this._normalizationScale;return t===void 0?function(e,t){if(t.constructor===Float32Array||typeof Float16Array<`u`&&t.constructor===Float16Array)return e;let n=ii(t);if(n===void 0)throw Error(`THREE.MathUtils: Invalid component type.`);return Math.round(e*n)}(e,this.array):Math.round(e*t)}},ys=class extends vs{constructor(e,t,n){super(new Uint16Array(e),t,n)}},bs=class extends vs{constructor(e,t,n){super(new Uint32Array(e),t,n)}},xs=class extends vs{constructor(e,t,n){super(new Float32Array(e),t,n)}},Ss=new Eo,Cs=new K,ws=new K,Ts=class{constructor(e=new K,t=-1){this.isSphere=!0,this.center=e,this.radius=t}set(e,t){return this.center.copy(e),this.radius=t,this}setFromPoints(e,t){let n=this.center;t===void 0?Ss.setFromPoints(e).getCenter(n):n.copy(t);let r=0;for(let t=0,i=e.length;t<i;t++)r=Math.max(r,n.distanceToSquared(e[t]));return this.radius=Math.sqrt(r),this}copy(e){return this.center.copy(e.center),this.radius=e.radius,this}isEmpty(){return this.radius<0}makeEmpty(){return this.center.set(0,0,0),this.radius=-1,this}containsPoint(e){return this.radius>=0&&e.distanceToSquared(this.center)<=this.radius*this.radius}distanceToPoint(e){return e.distanceTo(this.center)-this.radius}intersectsSphere(e){if(this.isEmpty()||e.isEmpty())return!1;let t=this.radius+e.radius;return e.center.distanceToSquared(this.center)<=t*t}intersectsBox(e){return e.intersectsSphere(this)}intersectsPlane(e){return Math.abs(e.distanceToPoint(this.center))<=this.radius}clampPoint(e,t){let n=this.center.distanceToSquared(e);return t.copy(e),n>this.radius*this.radius&&(t.sub(this.center).normalize(),t.multiplyScalar(this.radius).add(this.center)),t}getBoundingBox(e){return this.isEmpty()?e.makeEmpty():(e.set(this.center,this.center),e.expandByScalar(this.radius)),e}applyMatrix4(e){return this.center.applyMatrix4(e),this.radius*=e.getMaxScaleOnAxis(),this}translate(e){return this.center.add(e),this}expandByPoint(e){if(this.isEmpty())return this.center.copy(e),this.radius=0,this;Cs.subVectors(e,this.center);let t=Cs.lengthSq();if(t>this.radius*this.radius){let e=Math.sqrt(t),n=(e-this.radius)*.5;this.center.addScaledVector(Cs,n/e),this.radius+=n}return this}union(e){return e.isEmpty()||(this.isEmpty()?this.copy(e):this.center.equals(e.center)===!0?this.radius=Math.max(this.radius,e.radius):(ws.subVectors(e.center,this.center).setLength(e.radius),this.expandByPoint(Cs.copy(e.center).add(ws)),this.expandByPoint(Cs.copy(e.center).sub(ws)))),this}equals(e){return e.center.equals(this.center)&&e.radius===this.radius}clone(){return new this.constructor().copy(this)}toJSON(){return{radius:this.radius,center:this.center.toArray()}}fromJSON(e){return this.radius=e.radius,this.center.fromArray(e.center),this}},Es=0,ec=new Ei,tc=new to,nc=new K,rc=new Eo,ic=new Eo,ac=new K,oc=new K,sc=new K,cc=class e extends wr{constructor(){super(),this.isBufferGeometry=!0,Object.defineProperty(this,"id",{value:Es++}),this.uuid=ti(),this.name=``,this.type=`BufferGeometry`,this.index=null,this.indirect=null,this.indirectOffset=0,this.attributes={},this.morphAttributes={},this.morphTargetsRelative=!1,this.groups=[],this.boundingBox=null,this.boundingSphere=null,this.drawRange={start:0,count:1/0},this.userData={},this._transformed=!1}getIndex(){return this.index}setIndex(e){return this.index=Array.isArray(e)?new(function(e){for(let t=e.length-1;t>=0;--t)if(e[t]>=65535)return!0;return!1}(e)?bs:ys)(e,1):e,this}setIndirect(e,t=0){return this.indirect=e,this.indirectOffset=t,this}getIndirect(){return this.indirect}getAttribute(e){return this.attributes[e]}setAttribute(e,t){return this.attributes[e]=t,this}deleteAttribute(e){return delete this.attributes[e],this}hasAttribute(e){return this.attributes[e]!==void 0}addGroup(e,t,n=0){this.groups.push({start:e,count:t,materialIndex:n})}clearGroups(){this.groups=[]}setDrawRange(e,t){this.drawRange.start=e,this.drawRange.count=t}applyMatrix4(e){let t=this.attributes.position;t!==void 0&&(t.applyMatrix4(e),t.needsUpdate=!0);let n=this.attributes.normal;if(n!==void 0){let t=new q().getNormalMatrix(e);n.applyNormalMatrix(t),n.needsUpdate=!0}let r=this.attributes.tangent;return r!==void 0&&(r.transformDirection(e),r.needsUpdate=!0),this.boundingBox!==null&&this.computeBoundingBox(),this.boundingSphere!==null&&this.computeBoundingSphere(),this._transformed=!0,this}applyQuaternion(e){return ec.makeRotationFromQuaternion(e),this.applyMatrix4(ec),this}rotateX(e){return ec.makeRotationX(e),this.applyMatrix4(ec),this}rotateY(e){return ec.makeRotationY(e),this.applyMatrix4(ec),this}rotateZ(e){return ec.makeRotationZ(e),this.applyMatrix4(ec),this}translate(e,t,n){return ec.makeTranslation(e,t,n),this.applyMatrix4(ec),this}scale(e,t,n){return ec.makeScale(e,t,n),this.applyMatrix4(ec),this}lookAt(e){return tc.lookAt(e),tc.updateMatrix(),this.applyMatrix4(tc.matrix),this}center(){return this.computeBoundingBox(),this.boundingBox.getCenter(nc).negate(),this.translate(nc.x,nc.y,nc.z),this}setFromPoints(e){let t=this.getAttribute(`position`);if(t===void 0){let t=[];for(let n=0,r=e.length;n<r;n++){let r=e[n];t.push(r.x,r.y,r.z||0)}this.setAttribute(`position`,new xs(t,3))}else{let n=Math.min(e.length,t.count);for(let r=0;r<n;r++){let n=e[r];t.setXYZ(r,n.x,n.y,n.z||0)}e.length>t.count&&H(`BufferGeometry: Buffer size too small for points data. Use .dispose() and create a new geometry.`),t.needsUpdate=!0}return this}computeBoundingBox(){this.boundingBox===null&&(this.boundingBox=new Eo);let e=this.attributes.position,t=this.morphAttributes.position;if(e&&e.isGLBufferAttribute)U(`BufferGeometry.computeBoundingBox(): GLBufferAttribute requires a manual bounding box.`,this),this.boundingBox.set(new K(-1/0,-1/0,-1/0),new K(1/0,1/0,1/0));else{if(e!==void 0){if(this.boundingBox.setFromBufferAttribute(e),t)for(let e=0,n=t.length;e<n;e++){let n=t[e];rc.setFromBufferAttribute(n),this.morphTargetsRelative?(oc.addVectors(this.boundingBox.min,rc.min),sc.addVectors(this.boundingBox.max,rc.max),this.boundingBox.expandByPoint(oc),this.boundingBox.expandByPoint(sc)):(this.boundingBox.expandByPoint(rc.min),this.boundingBox.expandByPoint(rc.max))}}else this.boundingBox.makeEmpty();(isNaN(this.boundingBox.min.x)||isNaN(this.boundingBox.min.y)||isNaN(this.boundingBox.min.z))&&U(`BufferGeometry.computeBoundingBox(): Computed min/max have NaN values. The "position" attribute is likely to have NaN values.`,this)}}computeBoundingSphere(){this.boundingSphere===null&&(this.boundingSphere=new Ts);let e=this.attributes.position,t=this.morphAttributes.position;if(e&&e.isGLBufferAttribute)U(`BufferGeometry.computeBoundingSphere(): GLBufferAttribute requires a manual bounding sphere.`,this),this.boundingSphere.set(new K,1/0);else if(e){let n=this.boundingSphere.center;if(rc.setFromBufferAttribute(e),t)for(let e=0,n=t.length;e<n;e++){let n=t[e];ic.setFromBufferAttribute(n),this.morphTargetsRelative?(oc.addVectors(rc.min,ic.min),sc.addVectors(rc.max,ic.max),rc.expandByPoint(oc),rc.expandByPoint(sc)):(rc.expandByPoint(ic.min),rc.expandByPoint(ic.max))}rc.getCenter(n);let r=0;for(let t=0,i=e.count;t<i;t++)ac.fromBufferAttribute(e,t),r=Math.max(r,n.distanceToSquared(ac));if(t)for(let i=0,a=t.length;i<a;i++){let a=t[i],o=this.morphTargetsRelative;for(let t=0,i=a.count;t<i;t++)ac.fromBufferAttribute(a,t),o&&(nc.fromBufferAttribute(e,t),ac.add(nc)),r=Math.max(r,n.distanceToSquared(ac))}this.boundingSphere.radius=Math.sqrt(r),isNaN(this.boundingSphere.radius)&&U(`BufferGeometry.computeBoundingSphere(): Computed radius is NaN. The "position" attribute is likely to have NaN values.`,this)}}computeTangents(){let e=this.index,t=this.attributes;if(e===null||t.position===void 0||t.normal===void 0||t.uv===void 0){U(`BufferGeometry: .computeTangents() failed. Missing required attributes (index, position, normal or uv)`);return}let n=t.position,r=t.normal,i=t.uv,a=this.getAttribute(`tangent`);(a===void 0||a.count!==n.count)&&(a=new vs(new Float32Array(4*n.count),4),this.setAttribute(`tangent`,a));let o=[],s=[],c=new Uint8Array(n.count);for(let e=0;e<n.count;e++)o[e]=new K,s[e]=new K;let l=new K,u=new K,d=new K,f=new G,p=new G,m=new G,h=new K,g=new K;function _(e,t,r){c[e]=c[t]=c[r]=1,l.fromBufferAttribute(n,e),u.fromBufferAttribute(n,t),d.fromBufferAttribute(n,r),f.fromBufferAttribute(i,e),p.fromBufferAttribute(i,t),m.fromBufferAttribute(i,r),u.sub(l),d.sub(l),p.sub(f),m.sub(f);let a=1/(p.x*m.y-m.x*p.y);isFinite(a)&&(h.copy(u).multiplyScalar(m.y).addScaledVector(d,-p.y).multiplyScalar(a),g.copy(d).multiplyScalar(p.x).addScaledVector(u,-m.x).multiplyScalar(a),o[e].add(h),o[t].add(h),o[r].add(h),s[e].add(g),s[t].add(g),s[r].add(g))}let v=this.groups;v.length===0&&(v=[{start:0,count:e.count}]);for(let t=0,n=v.length;t<n;++t){let n=v[t],r=n.start,i=n.count;for(let t=r,n=Math.min(e.count,r+i);t<n;t+=3)_(e.getX(t+0),e.getX(t+1),e.getX(t+2))}let y=new K,b=new K,x=new K,S=new K;function C(e){x.fromBufferAttribute(r,e),S.copy(x);let t=o[e];y.copy(t),y.sub(x.multiplyScalar(x.dot(t))).normalize(),y.lengthSq()===0&&(Math.abs(S.x)<.9?y.set(1,0,0):y.set(0,1,0),y.crossVectors(S,y).normalize()),b.crossVectors(S,t);let n=b.dot(s[e])<0?-1:1;a.setXYZW(e,y.x,y.y,y.z,n)}for(let e=0,t=n.count;e<t;++e)c[e]&&C(e);this._transformed=!0}computeVertexNormals(){let e=this.index,t=this.getAttribute(`position`);if(t!==void 0){let n=this.getAttribute(`normal`);if(n===void 0||n.count!==t.count)n=new vs(new Float32Array(t.count*3),3),this.setAttribute(`normal`,n);else for(let e=0,t=n.count;e<t;e++)n.setXYZ(e,0,0,0);let r=new K,i=new K,a=new K,o=new K,s=new K,c=new K,l=new K,u=new K;if(e)for(let d=0,f=e.count;d<f;d+=3){let f=e.getX(d+0),p=e.getX(d+1),m=e.getX(d+2);r.fromBufferAttribute(t,f),i.fromBufferAttribute(t,p),a.fromBufferAttribute(t,m),l.subVectors(a,i),u.subVectors(r,i),l.cross(u),o.fromBufferAttribute(n,f),s.fromBufferAttribute(n,p),c.fromBufferAttribute(n,m),o.add(l),s.add(l),c.add(l),n.setXYZ(f,o.x,o.y,o.z),n.setXYZ(p,s.x,s.y,s.z),n.setXYZ(m,c.x,c.y,c.z)}else for(let e=0,o=t.count;e<o;e+=3)r.fromBufferAttribute(t,e+0),i.fromBufferAttribute(t,e+1),a.fromBufferAttribute(t,e+2),l.subVectors(a,i),u.subVectors(r,i),l.cross(u),n.setXYZ(e+0,l.x,l.y,l.z),n.setXYZ(e+1,l.x,l.y,l.z),n.setXYZ(e+2,l.x,l.y,l.z);this.normalizeNormals(),n.needsUpdate=!0}}normalizeNormals(){let e=this.attributes.normal;for(let t=0,n=e.count;t<n;t++)ac.fromBufferAttribute(e,t),ac.normalize(),e.setXYZ(t,ac.x,ac.y,ac.z)}toNonIndexed(){function t(e,t){let n=e.array,r=e.itemSize,i=e.normalized,a=new n.constructor(t.length*r),o=0,s=0;for(let i=0,c=t.length;i<c;i++){o=e.isInterleavedBufferAttribute?t[i]*e.data.stride+e.offset:t[i]*r;for(let e=0;e<r;e++)a[s++]=n[o++]}return new vs(a,r,i)}if(this.index===null)return H(`BufferGeometry.toNonIndexed(): BufferGeometry is already non-indexed.`),this;let n=new e,r=this.index.array,i=this.attributes;for(let e in i){let a=t(i[e],r);n.setAttribute(e,a)}let a=this.morphAttributes;for(let e in a){let i=[],o=a[e];for(let e=0,n=o.length;e<n;e++){let n=t(o[e],r);i.push(n)}n.morphAttributes[e]=i}n.morphTargetsRelative=this.morphTargetsRelative;let o=this.groups;for(let e=0,t=o.length;e<t;e++){let t=o[e];n.addGroup(t.start,t.count,t.materialIndex)}return n}toJSON(){let e={metadata:{version:4.7,type:`BufferGeometry`,generator:`BufferGeometry.toJSON`}};if(e.uuid=this.uuid,e.type=this.parameters!==void 0&&this._transformed===!0?`BufferGeometry`:this.type,e.name=this.name,Object.keys(this.userData).length>0&&(e.userData=this.userData),this.parameters!==void 0&&this._transformed!==!0){let t=this.parameters;for(let n in t)t[n]!==void 0&&(e[n]=t[n]);return e}e.data={attributes:{}};let t=this.index;t!==null&&(e.data.index={type:t.array.constructor.name,array:Array.prototype.slice.call(t.array)});let n=this.attributes;for(let t in n){let r=n[t];e.data.attributes[t]=r.toJSON(e.data)}let r={},i=!1;for(let t in this.morphAttributes){let n=this.morphAttributes[t],a=[];for(let t=0,r=n.length;t<r;t++){let r=n[t];a.push(r.toJSON(e.data))}a.length>0&&(r[t]=a,i=!0)}i&&(e.data.morphAttributes=r,e.data.morphTargetsRelative=this.morphTargetsRelative);let a=this.groups;a.length>0&&(e.data.groups=JSON.parse(JSON.stringify(a)));let o=this.boundingSphere;return o!==null&&(e.data.boundingSphere=o.toJSON()),e}clone(){return new this.constructor().copy(this)}copy(e){this.index=null,this.attributes={},this.morphAttributes={},this.groups=[],this.boundingBox=null,this.boundingSphere=null;let t={};this.name=e.name;let n=e.index;n!==null&&this.setIndex(n.clone());let r=e.attributes;for(let e in r){let n=r[e];this.setAttribute(e,n.clone(t))}let i=e.morphAttributes;for(let e in i){let n=[],r=i[e];for(let e=0,i=r.length;e<i;e++)n.push(r[e].clone(t));this.morphAttributes[e]=n}this.morphTargetsRelative=e.morphTargetsRelative;let a=e.groups;for(let e=0,t=a.length;e<t;e++){let t=a[e];this.addGroup(t.start,t.count,t.materialIndex)}let o=e.boundingBox;o!==null&&(this.boundingBox=o.clone());let s=e.boundingSphere;return s!==null&&(this.boundingSphere=s.clone()),this.drawRange.start=e.drawRange.start,this.drawRange.count=e.drawRange.count,this.userData=e.userData,this._transformed=e._transformed,this}dispose(){this.dispatchEvent({type:`dispose`})}},lc=new K,uc=new K,dc=new q,fc=class{constructor(e=new K(1,0,0),t=0){this.isPlane=!0,this.normal=e,this.constant=t}set(e,t){return this.normal.copy(e),this.constant=t,this}setComponents(e,t,n,r){return this.normal.set(e,t,n),this.constant=r,this}setFromNormalAndCoplanarPoint(e,t){return this.normal.copy(e),this.constant=-t.dot(this.normal),this}setFromCoplanarPoints(e,t,n){let r=lc.subVectors(n,t).cross(uc.subVectors(e,t)).normalize();return this.setFromNormalAndCoplanarPoint(r,e),this}copy(e){return this.normal.copy(e.normal),this.constant=e.constant,this}normalize(){let e=1/this.normal.length();return this.normal.multiplyScalar(e),this.constant*=e,this}negate(){return this.constant*=-1,this.normal.negate(),this}distanceToPoint(e){return this.normal.dot(e)+this.constant}distanceToSphere(e){return this.distanceToPoint(e.center)-e.radius}projectPoint(e,t){return t.copy(e).addScaledVector(this.normal,-this.distanceToPoint(e))}intersectLine(e,t,n=!0){let r=e.delta(lc),i=this.normal.dot(r);if(i===0)return this.distanceToPoint(e.start)===0?t.copy(e.start):null;let a=-(e.start.dot(this.normal)+this.constant)/i;return n===!0&&(a<0||a>1)?null:t.copy(e.start).addScaledVector(r,a)}intersectsLine(e){let t=this.distanceToPoint(e.start),n=this.distanceToPoint(e.end);return t<0&&n>0||n<0&&t>0}intersectsBox(e){return e.intersectsPlane(this)}intersectsSphere(e){return e.intersectsPlane(this)}coplanarPoint(e){return e.copy(this.normal).multiplyScalar(-this.constant)}applyMatrix4(e,t){let n=t||dc.getNormalMatrix(e),r=this.coplanarPoint(lc).applyMatrix4(e),i=this.normal.applyMatrix3(n).normalize();return this.constant=-r.dot(i),this}translate(e){return this.constant-=e.dot(this.normal),this}equals(e){return e.normal.equals(this.normal)&&e.constant===this.constant}clone(){return new this.constructor().copy(this)}toJSON(){return{normal:this.normal.toArray(),constant:this.constant}}fromJSON(e){return this.normal.fromArray(e.normal),this.constant=e.constant,this}},pc=0,mc=class extends wr{constructor(){super(),this.isMaterial=!0,Object.defineProperty(this,"id",{value:pc++}),this.uuid=ti(),this.name=``,this.type=`Material`,this.blending=1,this.side=0,this.vertexColors=!1,this.opacity=1,this.transparent=!1,this.alphaHash=!1,this.blendSrc=204,this.blendDst=205,this.blendEquation=100,this.blendSrcAlpha=null,this.blendDstAlpha=null,this.blendEquationAlpha=null,this.blendColor=new Y(0,0,0),this.blendAlpha=0,this.depthFunc=3,this.depthTest=!0,this.depthWrite=!0,this.stencilWriteMask=255,this.stencilFunc=519,this.stencilRef=0,this.stencilFuncMask=255,this.stencilFail=pr,this.stencilZFail=pr,this.stencilZPass=pr,this.stencilWrite=!1,this.clippingPlanes=null,this.clipIntersection=!1,this.clipShadows=!1,this.shadowSide=null,this.colorWrite=!0,this.precision=null,this.polygonOffset=!1,this.polygonOffsetFactor=0,this.polygonOffsetUnits=0,this.dithering=!1,this.alphaToCoverage=!1,this.premultipliedAlpha=!1,this.forceSinglePass=!1,this.allowOverride=!0,this.visible=!0,this.toneMapped=!0,this.userData={},this.version=0,this._alphaTest=0}get alphaTest(){return this._alphaTest}set alphaTest(e){this._alphaTest>0!=e>0&&this.version++,this._alphaTest=e}onBeforeRender(){}onBeforeCompile(){}customProgramCacheKey(){return this.onBeforeCompile.toString()}setValues(e){if(e!==void 0)for(let t in e){let n=e[t];if(n===void 0){H(`Material: parameter '${t}' has value of undefined.`);continue}let r=this[t];r===void 0?H(`Material: '${t}' is not a property of THREE.${this.type}.`):r&&r.isColor?r.set(n):r&&r.isVector2&&n&&n.isVector2||r&&r.isEuler&&n&&n.isEuler||r&&r.isVector3&&n&&n.isVector3?r.copy(n):this[t]=n}}toJSON(e){let t=e===void 0||typeof e==`string`;t&&(e={textures:{},images:{}});let n={metadata:{version:4.7,type:`Material`,generator:`Material.toJSON`}};n.uuid=this.uuid,n.type=this.type,n.blending=this.blending,n.side=this.side,n.shadowSide=this.shadowSide,n.vertexColors=this.vertexColors,n.opacity=this.opacity,n.transparent=this.transparent,n.blendSrc=this.blendSrc,n.blendDst=this.blendDst,n.blendEquation=this.blendEquation,n.blendSrcAlpha=this.blendSrcAlpha,n.blendDstAlpha=this.blendDstAlpha,n.blendEquationAlpha=this.blendEquationAlpha,n.blendColor=this.blendColor.getHex(),n.blendAlpha=this.blendAlpha,n.depthFunc=this.depthFunc,n.depthTest=this.depthTest,n.depthWrite=this.depthWrite,n.colorWrite=this.colorWrite,n.clipIntersection=this.clipIntersection,n.clipShadows=this.clipShadows,n.stencilWriteMask=this.stencilWriteMask,n.stencilFunc=this.stencilFunc,n.stencilRef=this.stencilRef,n.stencilFuncMask=this.stencilFuncMask,n.stencilFail=this.stencilFail,n.stencilZFail=this.stencilZFail,n.stencilZPass=this.stencilZPass,n.stencilWrite=this.stencilWrite,n.polygonOffset=this.polygonOffset,n.polygonOffsetFactor=this.polygonOffsetFactor,n.polygonOffsetUnits=this.polygonOffsetUnits,n.dithering=this.dithering,n.alphaTest=this.alphaTest,n.alphaHash=this.alphaHash,n.alphaToCoverage=this.alphaToCoverage,n.premultipliedAlpha=this.premultipliedAlpha,n.forceSinglePass=this.forceSinglePass,n.allowOverride=this.allowOverride,n.visible=this.visible,n.toneMapped=this.toneMapped,n.name=this.name,this.color&&this.color.isColor&&(n.color=this.color.getHex()),this.roughness!==void 0&&(n.roughness=this.roughness),this.metalness!==void 0&&(n.metalness=this.metalness),this.sheen!==void 0&&(n.sheen=this.sheen),this.sheenColor&&this.sheenColor.isColor&&(n.sheenColor=this.sheenColor.getHex()),this.sheenRoughness!==void 0&&(n.sheenRoughness=this.sheenRoughness),this.emissive&&this.emissive.isColor&&(n.emissive=this.emissive.getHex()),this.emissiveIntensity!==void 0&&(n.emissiveIntensity=this.emissiveIntensity),this.specular&&this.specular.isColor&&(n.specular=this.specular.getHex()),this.specularIntensity!==void 0&&(n.specularIntensity=this.specularIntensity),this.specularColor&&this.specularColor.isColor&&(n.specularColor=this.specularColor.getHex()),this.shininess!==void 0&&(n.shininess=this.shininess),this.clearcoat!==void 0&&(n.clearcoat=this.clearcoat),this.clearcoatRoughness!==void 0&&(n.clearcoatRoughness=this.clearcoatRoughness),this.diffuseRoughness!==void 0&&(n.diffuseRoughness=this.diffuseRoughness),this.diffuseRoughnessMap&&this.diffuseRoughnessMap.isTexture&&(n.diffuseRoughnessMap=this.diffuseRoughnessMap.toJSON(e).uuid),this.clearcoatMap&&this.clearcoatMap.isTexture&&(n.clearcoatMap=this.clearcoatMap.toJSON(e).uuid),this.clearcoatRoughnessMap&&this.clearcoatRoughnessMap.isTexture&&(n.clearcoatRoughnessMap=this.clearcoatRoughnessMap.toJSON(e).uuid),this.clearcoatNormalMap&&this.clearcoatNormalMap.isTexture&&(n.clearcoatNormalMap=this.clearcoatNormalMap.toJSON(e).uuid,n.clearcoatNormalScale=this.clearcoatNormalScale.toArray()),this.sheenColorMap&&this.sheenColorMap.isTexture&&(n.sheenColorMap=this.sheenColorMap.toJSON(e).uuid),this.sheenRoughnessMap&&this.sheenRoughnessMap.isTexture&&(n.sheenRoughnessMap=this.sheenRoughnessMap.toJSON(e).uuid),this.dispersion!==void 0&&(n.dispersion=this.dispersion),this.retroreflectivity!==void 0&&(n.retroreflectivity=this.retroreflectivity),this.iridescence!==void 0&&(n.iridescence=this.iridescence),this.iridescenceIOR!==void 0&&(n.iridescenceIOR=this.iridescenceIOR),this.iridescenceThicknessMinimum!==void 0&&(n.iridescenceThicknessMinimum=this.iridescenceThicknessMinimum),this.iridescenceThicknessMaximum!==void 0&&(n.iridescenceThicknessMaximum=this.iridescenceThicknessMaximum),this.iridescenceMap&&this.iridescenceMap.isTexture&&(n.iridescenceMap=this.iridescenceMap.toJSON(e).uuid),this.iridescenceThicknessMap&&this.iridescenceThicknessMap.isTexture&&(n.iridescenceThicknessMap=this.iridescenceThicknessMap.toJSON(e).uuid),this.anisotropy!==void 0&&(n.anisotropy=this.anisotropy),this.anisotropyRotation!==void 0&&(n.anisotropyRotation=this.anisotropyRotation),this.anisotropyMap&&this.anisotropyMap.isTexture&&(n.anisotropyMap=this.anisotropyMap.toJSON(e).uuid),this.map&&this.map.isTexture&&(n.map=this.map.toJSON(e).uuid),this.matcap&&this.matcap.isTexture&&(n.matcap=this.matcap.toJSON(e).uuid),this.alphaMap&&this.alphaMap.isTexture&&(n.alphaMap=this.alphaMap.toJSON(e).uuid),this.lightMap&&this.lightMap.isTexture&&(n.lightMap=this.lightMap.toJSON(e).uuid,n.lightMapIntensity=this.lightMapIntensity),this.aoMap&&this.aoMap.isTexture&&(n.aoMap=this.aoMap.toJSON(e).uuid,n.aoMapIntensity=this.aoMapIntensity),this.bumpMap&&this.bumpMap.isTexture&&(n.bumpMap=this.bumpMap.toJSON(e).uuid,n.bumpScale=this.bumpScale),this.normalMap&&this.normalMap.isTexture&&(n.normalMap=this.normalMap.toJSON(e).uuid,n.normalMapType=this.normalMapType,n.normalScale=this.normalScale.toArray()),this.displacementMap&&this.displacementMap.isTexture&&(n.displacementMap=this.displacementMap.toJSON(e).uuid,n.displacementScale=this.displacementScale,n.displacementBias=this.displacementBias),this.roughnessMap&&this.roughnessMap.isTexture&&(n.roughnessMap=this.roughnessMap.toJSON(e).uuid),this.metalnessMap&&this.metalnessMap.isTexture&&(n.metalnessMap=this.metalnessMap.toJSON(e).uuid),this.emissiveMap&&this.emissiveMap.isTexture&&(n.emissiveMap=this.emissiveMap.toJSON(e).uuid),this.specularMap&&this.specularMap.isTexture&&(n.specularMap=this.specularMap.toJSON(e).uuid),this.specularIntensityMap&&this.specularIntensityMap.isTexture&&(n.specularIntensityMap=this.specularIntensityMap.toJSON(e).uuid),this.specularColorMap&&this.specularColorMap.isTexture&&(n.specularColorMap=this.specularColorMap.toJSON(e).uuid),this.envMap&&this.envMap.isTexture&&(n.envMap=this.envMap.toJSON(e).uuid,this.combine!==void 0&&(n.combine=this.combine)),this.envMapRotation!==void 0&&(n.envMapRotation=this.envMapRotation.toArray()),this.envMapIntensity!==void 0&&(n.envMapIntensity=this.envMapIntensity),this.reflectivity!==void 0&&(n.reflectivity=this.reflectivity),this.refractionRatio!==void 0&&(n.refractionRatio=this.refractionRatio),this.gradientMap&&this.gradientMap.isTexture&&(n.gradientMap=this.gradientMap.toJSON(e).uuid),this.transmission!==void 0&&(n.transmission=this.transmission),this.transmissionMap&&this.transmissionMap.isTexture&&(n.transmissionMap=this.transmissionMap.toJSON(e).uuid),this.thickness!==void 0&&(n.thickness=this.thickness),this.thicknessMap&&this.thicknessMap.isTexture&&(n.thicknessMap=this.thicknessMap.toJSON(e).uuid),this.attenuationDistance!==void 0&&(n.attenuationDistance=this.attenuationDistance),this.attenuationColor!==void 0&&(n.attenuationColor=this.attenuationColor.getHex()),this.size!==void 0&&(n.size=this.size),this.sizeAttenuation!==void 0&&(n.sizeAttenuation=this.sizeAttenuation),Array.isArray(this.clippingPlanes)&&this.clippingPlanes.length>0&&(n.clippingPlanes=this.clippingPlanes.map(e=>e.toJSON())),this.rotation!==void 0&&(n.rotation=this.rotation),this.depthPacking!==void 0&&(n.depthPacking=this.depthPacking),this.linewidth!==void 0&&(n.linewidth=this.linewidth),this.linecap!==void 0&&(n.linecap=this.linecap),this.linejoin!==void 0&&(n.linejoin=this.linejoin),this.dashSize!==void 0&&(n.dashSize=this.dashSize),this.gapSize!==void 0&&(n.gapSize=this.gapSize),this.scale!==void 0&&(n.scale=this.scale),this.wireframe!==void 0&&(n.wireframe=this.wireframe),this.wireframeLinewidth!==void 0&&(n.wireframeLinewidth=this.wireframeLinewidth),this.wireframeLinecap!==void 0&&(n.wireframeLinecap=this.wireframeLinecap),this.wireframeLinejoin!==void 0&&(n.wireframeLinejoin=this.wireframeLinejoin),this.flatShading!==void 0&&(n.flatShading=this.flatShading),this.fog!==void 0&&(n.fog=this.fog),Object.keys(this.userData).length>0&&(n.userData=this.userData);function r(e){let t=[];for(let n in e){let r=e[n];delete r.metadata,t.push(r)}return t}if(t){let t=r(e.textures),i=r(e.images);t.length>0&&(n.textures=t),i.length>0&&(n.images=i)}return n}fromJSON(e,t){if(e.uuid!==void 0&&(this.uuid=e.uuid),e.name!==void 0&&(this.name=e.name),e.color!==void 0&&this.color!==void 0&&this.color.setHex(e.color),e.roughness!==void 0&&(this.roughness=e.roughness),e.metalness!==void 0&&(this.metalness=e.metalness),e.sheen!==void 0&&(this.sheen=e.sheen),e.sheenColor!==void 0&&(this.sheenColor=new Y().setHex(e.sheenColor)),e.sheenRoughness!==void 0&&(this.sheenRoughness=e.sheenRoughness),e.emissive!==void 0&&this.emissive!==void 0&&this.emissive.setHex(e.emissive),e.specular!==void 0&&this.specular!==void 0&&this.specular.setHex(e.specular),e.specularIntensity!==void 0&&(this.specularIntensity=e.specularIntensity),e.specularColor!==void 0&&this.specularColor!==void 0&&this.specularColor.setHex(e.specularColor),e.shininess!==void 0&&(this.shininess=e.shininess),e.clearcoat!==void 0&&(this.clearcoat=e.clearcoat),e.clearcoatRoughness!==void 0&&(this.clearcoatRoughness=e.clearcoatRoughness),e.diffuseRoughness!==void 0&&(this.diffuseRoughness=e.diffuseRoughness),e.dispersion!==void 0&&(this.dispersion=e.dispersion),e.retroreflectivity!==void 0&&(this.retroreflectivity=e.retroreflectivity),e.iridescence!==void 0&&(this.iridescence=e.iridescence),e.iridescenceIOR!==void 0&&(this.iridescenceIOR=e.iridescenceIOR),e.iridescenceThicknessMinimum!==void 0&&(this.iridescenceThicknessMinimum=e.iridescenceThicknessMinimum),e.iridescenceThicknessMaximum!==void 0&&(this.iridescenceThicknessMaximum=e.iridescenceThicknessMaximum),e.iridescenceThicknessRange!==void 0&&(this.iridescenceThicknessMinimum=e.iridescenceThicknessRange[0],this.iridescenceThicknessMaximum=e.iridescenceThicknessRange[1]),e.transmission!==void 0&&(this.transmission=e.transmission),e.thickness!==void 0&&(this.thickness=e.thickness),e.attenuationDistance!==void 0&&(this.attenuationDistance=e.attenuationDistance===null?1/0:e.attenuationDistance),e.attenuationColor!==void 0&&this.attenuationColor!==void 0&&this.attenuationColor.setHex(e.attenuationColor),e.anisotropy!==void 0&&(this.anisotropy=e.anisotropy),e.anisotropyRotation!==void 0&&(this.anisotropyRotation=e.anisotropyRotation),e.fog!==void 0&&(this.fog=e.fog),e.flatShading!==void 0&&(this.flatShading=e.flatShading),e.blending!==void 0&&(this.blending=e.blending),e.combine!==void 0&&(this.combine=e.combine),e.side!==void 0&&(this.side=e.side),e.shadowSide!==void 0&&(this.shadowSide=e.shadowSide),e.opacity!==void 0&&(this.opacity=e.opacity),e.transparent!==void 0&&(this.transparent=e.transparent),e.alphaTest!==void 0&&(this.alphaTest=e.alphaTest),e.alphaHash!==void 0&&(this.alphaHash=e.alphaHash),e.depthFunc!==void 0&&(this.depthFunc=e.depthFunc),e.depthTest!==void 0&&(this.depthTest=e.depthTest),e.depthWrite!==void 0&&(this.depthWrite=e.depthWrite),e.colorWrite!==void 0&&(this.colorWrite=e.colorWrite),e.clippingPlanes!==void 0&&(this.clippingPlanes=e.clippingPlanes.map(e=>new fc().fromJSON(e))),e.clipIntersection!==void 0&&(this.clipIntersection=e.clipIntersection),e.clipShadows!==void 0&&(this.clipShadows=e.clipShadows),e.depthPacking!==void 0&&(this.depthPacking=e.depthPacking),e.blendSrc!==void 0&&(this.blendSrc=e.blendSrc),e.blendDst!==void 0&&(this.blendDst=e.blendDst),e.blendEquation!==void 0&&(this.blendEquation=e.blendEquation),e.blendSrcAlpha!==void 0&&(this.blendSrcAlpha=e.blendSrcAlpha),e.blendDstAlpha!==void 0&&(this.blendDstAlpha=e.blendDstAlpha),e.blendEquationAlpha!==void 0&&(this.blendEquationAlpha=e.blendEquationAlpha),e.blendColor!==void 0&&this.blendColor!==void 0&&this.blendColor.setHex(e.blendColor),e.blendAlpha!==void 0&&(this.blendAlpha=e.blendAlpha),e.stencilWriteMask!==void 0&&(this.stencilWriteMask=e.stencilWriteMask),e.stencilFunc!==void 0&&(this.stencilFunc=e.stencilFunc),e.stencilRef!==void 0&&(this.stencilRef=e.stencilRef),e.stencilFuncMask!==void 0&&(this.stencilFuncMask=e.stencilFuncMask),e.stencilFail!==void 0&&(this.stencilFail=e.stencilFail),e.stencilZFail!==void 0&&(this.stencilZFail=e.stencilZFail),e.stencilZPass!==void 0&&(this.stencilZPass=e.stencilZPass),e.stencilWrite!==void 0&&(this.stencilWrite=e.stencilWrite),e.wireframe!==void 0&&(this.wireframe=e.wireframe),e.wireframeLinewidth!==void 0&&(this.wireframeLinewidth=e.wireframeLinewidth),e.wireframeLinecap!==void 0&&(this.wireframeLinecap=e.wireframeLinecap),e.wireframeLinejoin!==void 0&&(this.wireframeLinejoin=e.wireframeLinejoin),e.rotation!==void 0&&(this.rotation=e.rotation),e.linewidth!==void 0&&(this.linewidth=e.linewidth),e.linecap!==void 0&&(this.linecap=e.linecap),e.linejoin!==void 0&&(this.linejoin=e.linejoin),e.dashSize!==void 0&&(this.dashSize=e.dashSize),e.gapSize!==void 0&&(this.gapSize=e.gapSize),e.scale!==void 0&&(this.scale=e.scale),e.polygonOffset!==void 0&&(this.polygonOffset=e.polygonOffset),e.polygonOffsetFactor!==void 0&&(this.polygonOffsetFactor=e.polygonOffsetFactor),e.polygonOffsetUnits!==void 0&&(this.polygonOffsetUnits=e.polygonOffsetUnits),e.dithering!==void 0&&(this.dithering=e.dithering),e.alphaToCoverage!==void 0&&(this.alphaToCoverage=e.alphaToCoverage),e.premultipliedAlpha!==void 0&&(this.premultipliedAlpha=e.premultipliedAlpha),e.forceSinglePass!==void 0&&(this.forceSinglePass=e.forceSinglePass),e.allowOverride!==void 0&&(this.allowOverride=e.allowOverride),e.visible!==void 0&&(this.visible=e.visible),e.toneMapped!==void 0&&(this.toneMapped=e.toneMapped),e.userData!==void 0&&(this.userData=e.userData),e.vertexColors!==void 0&&(this.vertexColors=typeof e.vertexColors==`number`?e.vertexColors>0:e.vertexColors),e.size!==void 0&&(this.size=e.size),e.sizeAttenuation!==void 0&&(this.sizeAttenuation=e.sizeAttenuation),e.map!==void 0&&(this.map=t[e.map]||null),e.matcap!==void 0&&(this.matcap=t[e.matcap]||null),e.alphaMap!==void 0&&(this.alphaMap=t[e.alphaMap]||null),e.bumpMap!==void 0&&(this.bumpMap=t[e.bumpMap]||null),e.bumpScale!==void 0&&(this.bumpScale=e.bumpScale),e.normalMap!==void 0&&(this.normalMap=t[e.normalMap]||null),e.normalMapType!==void 0&&(this.normalMapType=e.normalMapType),e.normalScale!==void 0){let t=e.normalScale;Array.isArray(t)===!1&&(t=[t,t]),this.normalScale=new G().fromArray(t)}return e.displacementMap!==void 0&&(this.displacementMap=t[e.displacementMap]||null),e.displacementScale!==void 0&&(this.displacementScale=e.displacementScale),e.displacementBias!==void 0&&(this.displacementBias=e.displacementBias),e.roughnessMap!==void 0&&(this.roughnessMap=t[e.roughnessMap]||null),e.metalnessMap!==void 0&&(this.metalnessMap=t[e.metalnessMap]||null),e.emissiveMap!==void 0&&(this.emissiveMap=t[e.emissiveMap]||null),e.emissiveIntensity!==void 0&&(this.emissiveIntensity=e.emissiveIntensity),e.specularMap!==void 0&&(this.specularMap=t[e.specularMap]||null),e.specularIntensityMap!==void 0&&(this.specularIntensityMap=t[e.specularIntensityMap]||null),e.specularColorMap!==void 0&&(this.specularColorMap=t[e.specularColorMap]||null),e.envMap!==void 0&&(this.envMap=t[e.envMap]||null),e.envMapRotation!==void 0&&this.envMapRotation.fromArray(e.envMapRotation),e.envMapIntensity!==void 0&&(this.envMapIntensity=e.envMapIntensity),e.reflectivity!==void 0&&(this.reflectivity=e.reflectivity),e.refractionRatio!==void 0&&(this.refractionRatio=e.refractionRatio),e.lightMap!==void 0&&(this.lightMap=t[e.lightMap]||null),e.lightMapIntensity!==void 0&&(this.lightMapIntensity=e.lightMapIntensity),e.aoMap!==void 0&&(this.aoMap=t[e.aoMap]||null),e.aoMapIntensity!==void 0&&(this.aoMapIntensity=e.aoMapIntensity),e.gradientMap!==void 0&&(this.gradientMap=t[e.gradientMap]||null),e.clearcoatMap!==void 0&&(this.clearcoatMap=t[e.clearcoatMap]||null),e.clearcoatRoughnessMap!==void 0&&(this.clearcoatRoughnessMap=t[e.clearcoatRoughnessMap]||null),e.clearcoatNormalMap!==void 0&&(this.clearcoatNormalMap=t[e.clearcoatNormalMap]||null),e.clearcoatNormalScale!==void 0&&(this.clearcoatNormalScale=new G().fromArray(e.clearcoatNormalScale)),e.diffuseRoughnessMap!==void 0&&(this.diffuseRoughnessMap=t[e.diffuseRoughnessMap]||null),e.iridescenceMap!==void 0&&(this.iridescenceMap=t[e.iridescenceMap]||null),e.iridescenceThicknessMap!==void 0&&(this.iridescenceThicknessMap=t[e.iridescenceThicknessMap]||null),e.transmissionMap!==void 0&&(this.transmissionMap=t[e.transmissionMap]||null),e.thicknessMap!==void 0&&(this.thicknessMap=t[e.thicknessMap]||null),e.anisotropyMap!==void 0&&(this.anisotropyMap=t[e.anisotropyMap]||null),e.sheenColorMap!==void 0&&(this.sheenColorMap=t[e.sheenColorMap]||null),e.sheenRoughnessMap!==void 0&&(this.sheenRoughnessMap=t[e.sheenRoughnessMap]||null),this}clone(){return new this.constructor().copy(this)}copy(e){this.name=e.name,this.blending=e.blending,this.side=e.side,this.vertexColors=e.vertexColors,this.opacity=e.opacity,this.transparent=e.transparent,this.blendSrc=e.blendSrc,this.blendDst=e.blendDst,this.blendEquation=e.blendEquation,this.blendSrcAlpha=e.blendSrcAlpha,this.blendDstAlpha=e.blendDstAlpha,this.blendEquationAlpha=e.blendEquationAlpha,this.blendColor.copy(e.blendColor),this.blendAlpha=e.blendAlpha,this.depthFunc=e.depthFunc,this.depthTest=e.depthTest,this.depthWrite=e.depthWrite,this.stencilWriteMask=e.stencilWriteMask,this.stencilFunc=e.stencilFunc,this.stencilRef=e.stencilRef,this.stencilFuncMask=e.stencilFuncMask,this.stencilFail=e.stencilFail,this.stencilZFail=e.stencilZFail,this.stencilZPass=e.stencilZPass,this.stencilWrite=e.stencilWrite;let t=e.clippingPlanes,n=null;if(t!==null){let e=t.length;n=Array(e);for(let r=0;r!==e;++r)n[r]=t[r].clone()}return this.clippingPlanes=n,this.clipIntersection=e.clipIntersection,this.clipShadows=e.clipShadows,this.shadowSide=e.shadowSide,this.colorWrite=e.colorWrite,this.precision=e.precision,this.polygonOffset=e.polygonOffset,this.polygonOffsetFactor=e.polygonOffsetFactor,this.polygonOffsetUnits=e.polygonOffsetUnits,this.dithering=e.dithering,this.alphaTest=e.alphaTest,this.alphaHash=e.alphaHash,this.alphaToCoverage=e.alphaToCoverage,this.premultipliedAlpha=e.premultipliedAlpha,this.forceSinglePass=e.forceSinglePass,this.allowOverride=e.allowOverride,this.visible=e.visible,this.toneMapped=e.toneMapped,this.userData=JSON.parse(JSON.stringify(e.userData)),this}dispose(){this.dispatchEvent({type:`dispose`})}set needsUpdate(e){e===!0&&this.version++}},hc=new K,gc=new K,_c=new K,vc=new K,yc=class{constructor(e=new K,t=new K(0,0,-1)){this.origin=e,this.direction=t}set(e,t){return this.origin.copy(e),this.direction.copy(t),this}copy(e){return this.origin.copy(e.origin),this.direction.copy(e.direction),this}at(e,t){return t.copy(this.origin).addScaledVector(this.direction,e)}lookAt(e){return this.direction.copy(e).sub(this.origin).normalize(),this}recast(e){return this.origin.copy(this.at(e,hc)),this}closestPointToPoint(e,t){t.subVectors(e,this.origin);let n=t.dot(this.direction);return n<0?t.copy(this.origin):t.copy(this.origin).addScaledVector(this.direction,n)}distanceToPoint(e){return Math.sqrt(this.distanceSqToPoint(e))}distanceSqToPoint(e){let t=hc.subVectors(e,this.origin).dot(this.direction);return t<0?this.origin.distanceToSquared(e):(hc.copy(this.origin).addScaledVector(this.direction,t),hc.distanceToSquared(e))}distanceSqToSegment(e,t,n,r){gc.copy(e).add(t).multiplyScalar(.5),_c.copy(t).sub(e).normalize(),vc.copy(this.origin).sub(gc);let i=e.distanceTo(t)*.5,a=-this.direction.dot(_c),o=vc.dot(this.direction),s=-vc.dot(_c),c=vc.lengthSq(),l=Math.abs(1-a*a),u,d,f,p;if(l>0){if(u=a*s-o,d=a*o-s,p=i*l,u>=0){if(d>=-p){if(d<=p){let e=1/l;u*=e,d*=e,f=u*(u+a*d+2*o)+d*(a*u+d+2*s)+c}else d=i,u=Math.max(0,-(a*d+o)),f=-u*u+d*(d+2*s)+c}else d=-i,u=Math.max(0,-(a*d+o)),f=-u*u+d*(d+2*s)+c}else d<=-p?(u=Math.max(0,-(-a*i+o)),d=u>0?-i:Math.min(Math.max(-i,-s),i),f=-u*u+d*(d+2*s)+c):d<=p?(u=0,d=Math.min(Math.max(-i,-s),i),f=d*(d+2*s)+c):(u=Math.max(0,-(a*i+o)),d=u>0?i:Math.min(Math.max(-i,-s),i),f=-u*u+d*(d+2*s)+c)}else d=a>0?-i:i,u=Math.max(0,-(a*d+o)),f=-u*u+d*(d+2*s)+c;return n&&n.copy(this.origin).addScaledVector(this.direction,u),r&&r.copy(gc).addScaledVector(_c,d),f}intersectSphere(e,t){if(e.radius<0)return null;hc.subVectors(e.center,this.origin);let n=hc.dot(this.direction),r=hc.dot(hc)-n*n,i=e.radius*e.radius;if(r>i)return null;let a=Math.sqrt(i-r),o=n-a,s=n+a;return s<0?null:o<0?this.at(s,t):this.at(o,t)}intersectsSphere(e){return e.radius<0?!1:this.distanceSqToPoint(e.center)<=e.radius*e.radius}distanceToPlane(e){let t=e.normal.dot(this.direction);if(t===0)return e.distanceToPoint(this.origin)===0?0:null;let n=-(this.origin.dot(e.normal)+e.constant)/t;return n>=0?n:null}intersectPlane(e,t){let n=this.distanceToPlane(e);return n===null?null:this.at(n,t)}intersectsPlane(e){let t=e.distanceToPoint(this.origin);return t===0||e.normal.dot(this.direction)*t<0}intersectBox(e,t){let n,r,i,a,o,s,c=1/this.direction.x,l=1/this.direction.y,u=1/this.direction.z,d=this.origin;return c>=0?(n=(e.min.x-d.x)*c,r=(e.max.x-d.x)*c):(n=(e.max.x-d.x)*c,r=(e.min.x-d.x)*c),l>=0?(i=(e.min.y-d.y)*l,a=(e.max.y-d.y)*l):(i=(e.max.y-d.y)*l,a=(e.min.y-d.y)*l),n>a||i>r||((i>n||isNaN(n))&&(n=i),(a<r||isNaN(r))&&(r=a),u>=0?(o=(e.min.z-d.z)*u,s=(e.max.z-d.z)*u):(o=(e.max.z-d.z)*u,s=(e.min.z-d.z)*u),n>s||o>r)||((o>n||n!==n)&&(n=o),(s<r||r!==r)&&(r=s),r<0)?null:this.at(n>=0?n:r,t)}intersectsBox(e){return this.intersectBox(e,hc)!==null}intersectTriangle(e,t,n,r,i){let a=this.origin,o=this.direction,s=o.x,c=o.y,l=o.z,u=e.x-a.x,d=e.y-a.y,f=e.z-a.z,p=t.x-a.x,m=t.y-a.y,h=t.z-a.z,g=n.x-a.x,_=n.y-a.y,v=n.z-a.z,y=Math.abs(s),b=Math.abs(c),x=Math.abs(l),S,C,w,T,E,D,O,k,A,j,M,N;if(y>=b&&y>=x?(w=s,D=u,A=p,N=g,s>=0?(S=c,C=l,T=d,E=f,O=m,k=h,j=_,M=v):(S=l,C=c,T=f,E=d,O=h,k=m,j=v,M=_)):b>=x?(w=c,D=d,A=m,N=_,c>=0?(S=l,C=s,T=f,E=u,O=h,k=p,j=v,M=g):(S=s,C=l,T=u,E=f,O=p,k=h,j=g,M=v)):(w=l,D=f,A=h,N=v,l>=0?(S=s,C=c,T=u,E=d,O=p,k=m,j=g,M=_):(S=c,C=s,T=d,E=u,O=m,k=p,j=_,M=g)),w===0)return null;let ee=S/w,P=C/w,te=1/w,F=T-ee*D,ne=E-P*D,re=O-ee*A,ie=k-P*A,I=j-ee*N,L=M-P*N,ae=I*ie-L*re,oe=F*L-ne*I,se=re*ne-ie*F;if(r){if(ae<0||oe<0||se<0)return null}else if((ae<0||oe<0||se<0)&&(ae>0||oe>0||se>0))return null;let ce=ae+oe+se;if(ce===0)return null;let le=te*(ae*D+oe*A+se*N);return(ce>0?le<0:le>0)?null:this.at(le/ce,i)}applyMatrix4(e){return this.origin.applyMatrix4(e),this.direction.transformDirection(e),this}equals(e){return e.origin.equals(this.origin)&&e.direction.equals(this.direction)}clone(){return new this.constructor().copy(this)}},bc=class extends mc{constructor(e){super(),this.isMeshBasicMaterial=!0,this.type=`MeshBasicMaterial`,this.color=new Y(0xffffff),this.map=null,this.lightMap=null,this.lightMapIntensity=1,this.aoMap=null,this.aoMapIntensity=1,this.specularMap=null,this.alphaMap=null,this.envMap=null,this.envMapRotation=new la,this.combine=0,this.reflectivity=1,this.refractionRatio=.98,this.wireframe=!1,this.wireframeLinewidth=1,this.wireframeLinecap=`round`,this.wireframeLinejoin=`round`,this.fog=!0,this.setValues(e)}copy(e){return super.copy(e),this.color.copy(e.color),this.map=e.map,this.lightMap=e.lightMap,this.lightMapIntensity=e.lightMapIntensity,this.aoMap=e.aoMap,this.aoMapIntensity=e.aoMapIntensity,this.specularMap=e.specularMap,this.alphaMap=e.alphaMap,this.envMap=e.envMap,this.envMapRotation.copy(e.envMapRotation),this.combine=e.combine,this.reflectivity=e.reflectivity,this.refractionRatio=e.refractionRatio,this.wireframe=e.wireframe,this.wireframeLinewidth=e.wireframeLinewidth,this.wireframeLinecap=e.wireframeLinecap,this.wireframeLinejoin=e.wireframeLinejoin,this.fog=e.fog,this}},xc=new Ei,Sc=new yc,Cc=new Ts,wc=new K,Tc=new K,Ec=new K,el=new K,tl=new K,nl=new K,rl=new K,il=new G,al=new G,ol=new G,sl=new xi,cl=new xi,ll=new K,ul=new K,dl=class extends to{constructor(e=new cc,t=new bc){super(),this.isMesh=!0,this.type=`Mesh`,this.geometry=e,this.material=t,this.morphTargetDictionary=void 0,this.morphTargetInfluences=void 0,this.count=1,this.updateMorphTargets()}copy(e,t){return super.copy(e,t),this.morphTargetInfluences=e.morphTargetInfluences===void 0?void 0:e.morphTargetInfluences.slice(),this.morphTargetDictionary=e.morphTargetDictionary===void 0?void 0:Object.assign({},e.morphTargetDictionary),this.material=Array.isArray(e.material)?e.material.slice():e.material,this.geometry=e.geometry,this.count=e.count,this}updateMorphTargets(){let e=this.geometry.morphAttributes,t=Object.keys(e);if(t.length>0){let n=e[t[0]];if(n!==void 0){this.morphTargetInfluences=[],this.morphTargetDictionary={};for(let e=0,t=n.length;e<t;e++){let t=n[e].name||String(e);this.morphTargetInfluences.push(0),this.morphTargetDictionary[t]=e}}}}getVertexPosition(e,t){return this.getVertexAttribute(`position`,e,t)}getVertexAttribute(e,t,n){let r=this.geometry,i=r.attributes[e],a=r.morphAttributes[e],o=r.morphTargetsRelative;n.fromBufferAttribute(i,t);let s=this.morphTargetInfluences;if(a&&s){cl.setScalar(0);for(let e=0,r=a.length;e<r;e++){let r=s[e];r!==0&&(sl.fromBufferAttribute(a[e],t),o?cl.addScaledVector(sl,r):cl.addScaledVector(sl.sub(n),r))}n.add(cl)}return n}intersectsFrustum(e){return e.intersectsObject(this)}raycast(e,t){let n=this.geometry,r=this.material,i=this.matrixWorld;r!==void 0&&(n.boundingSphere===null&&n.computeBoundingSphere(),Cc.copy(n.boundingSphere),Cc.applyMatrix4(i),Sc.copy(e.ray).recast(e.near),Cc.containsPoint(Sc.origin)===!1&&(Sc.intersectSphere(Cc,wc)===null||Sc.origin.distanceToSquared(wc)>(e.far-e.near)**2)||(xc.copy(i).invert(),Sc.copy(e.ray).applyMatrix4(xc),(n.boundingBox===null||Sc.intersectsBox(n.boundingBox)!==!1)&&this._computeIntersections(e,t,Sc)))}_computeIntersections(e,t,n){let r,i=this.geometry,a=this.material,o=i.index,s=i.attributes.position,c=i.attributes.uv,l=i.attributes.uv1,u=i.attributes.normal,d=i.groups,f=i.drawRange;if(o!==null){if(Array.isArray(a))for(let i=0,s=d.length;i<s;i++){let s=d[i],p=a[s.materialIndex],m=Math.max(s.start,f.start),h=Math.min(o.count,Math.min(s.start+s.count,f.start+f.count));for(let i=m,a=h;i<a;i+=3){let a=o.getX(i),d=o.getX(i+1),f=o.getX(i+2);(r=fl(this,p,e,n,c,l,u,a,d,f))&&(r.faceIndex=Math.floor(i/3),r.face.materialIndex=s.materialIndex,t.push(r))}}else{let i=Math.max(0,f.start),s=Math.min(o.count,f.start+f.count);for(let d=i,f=s;d<f;d+=3){let i=o.getX(d),s=o.getX(d+1),f=o.getX(d+2);(r=fl(this,a,e,n,c,l,u,i,s,f))&&(r.faceIndex=Math.floor(d/3),t.push(r))}}}else if(s!==void 0){if(Array.isArray(a))for(let i=0,o=d.length;i<o;i++){let o=d[i],p=a[o.materialIndex],m=Math.max(o.start,f.start),h=Math.min(s.count,Math.min(o.start+o.count,f.start+f.count));for(let i=m,a=h;i<a;i+=3){let a=i,s=i+1,d=i+2;(r=fl(this,p,e,n,c,l,u,a,s,d))&&(r.faceIndex=Math.floor(i/3),r.face.materialIndex=o.materialIndex,t.push(r))}}else{let i=Math.max(0,f.start),o=Math.min(s.count,f.start+f.count);for(let s=i,d=o;s<d;s+=3){let i=s,o=s+1,d=s+2;(r=fl(this,a,e,n,c,l,u,i,o,d))&&(r.faceIndex=Math.floor(s/3),t.push(r))}}}}};function fl(e,t,n,r,i,a,o,s,c,l){e.getVertexAttribute(`position`,s,Tc),e.getVertexAttribute(`position`,c,Ec),e.getVertexAttribute(`position`,l,el);let u=function(e,t,n,r,i,a,o,s){if((t.side===1?r.intersectTriangle(o,a,i,!0,s):r.intersectTriangle(i,a,o,t.side===0,s))===null)return null;ul.copy(s),ul.applyMatrix4(e.matrixWorld);let c=n.ray.origin.distanceTo(ul);return c<n.near||c>n.far?null:{distance:c,point:ul.clone(),object:e}}(e,t,n,r,Tc,Ec,el,ll);if(u){let t=new K;To.getBarycoord(ll,Tc,Ec,el,t),i&&(e.getVertexAttribute(`uv`,s,il),e.getVertexAttribute(`uv`,c,al),e.getVertexAttribute(`uv`,l,ol),u.uv=new G().addScaledVector(il,t.x).addScaledVector(al,t.y).addScaledVector(ol,t.z)),a&&(e.getVertexAttribute(`uv1`,s,il),e.getVertexAttribute(`uv1`,c,al),e.getVertexAttribute(`uv1`,l,ol),u.uv1=new G().addScaledVector(il,t.x).addScaledVector(al,t.y).addScaledVector(ol,t.z)),o&&(e.getVertexAttribute(`normal`,s,tl),e.getVertexAttribute(`normal`,c,nl),e.getVertexAttribute(`normal`,l,rl),u.normal=new K().addScaledVector(tl,t.x).addScaledVector(nl,t.y).addScaledVector(rl,t.z),u.normal.dot(r.direction)>0&&u.normal.multiplyScalar(-1));let n={a:s,b:c,c:l,normal:new K,materialIndex:0};To.getNormal(Tc,Ec,el,n.normal),u.face=n,u.barycoord=t}return u}var pl=class extends bi{constructor(e=null,t=1,n=1,r,i,a,o,s,c=be,l=be,u,d){super(null,a,o,s,c,l,r,i,u,d),this.isDataTexture=!0,this.image={data:e,width:t,height:n},this.generateMipmaps=!1,this.flipY=!1,this.unpackAlignment=1}},ml=class extends vs{constructor(e,t,n,r=1){super(e,t,n),this.isInstancedBufferAttribute=!0,this.meshPerAttribute=r}copy(e){return super.copy(e),this.meshPerAttribute=e.meshPerAttribute,this}toJSON(){let e=super.toJSON();return e.meshPerAttribute=this.meshPerAttribute,e.isInstancedBufferAttribute=!0,e}},hl=new Ts,gl=new G(.5,.5),_l=new K,vl=class{constructor(e=new fc,t=new fc,n=new fc,r=new fc,i=new fc,a=new fc){this.planes=[e,t,n,r,i,a]}set(e,t,n,r,i,a){let o=this.planes;return o[0].copy(e),o[1].copy(t),o[2].copy(n),o[3].copy(r),o[4].copy(i),o[5].copy(a),this}copy(e){let t=this.planes;for(let n=0;n<6;n++)t[n].copy(e.planes[n]);return this}setFromProjectionMatrix(e,t=_r,n=!1){let r=this.planes,i=e.elements,a=i[0],o=i[1],s=i[2],c=i[3],l=i[4],u=i[5],d=i[6],f=i[7],p=i[8],m=i[9],h=i[10],g=i[11],_=i[12],v=i[13],y=i[14],b=i[15];if(r[0].setComponents(c-a,f-l,g-p,b-_).normalize(),r[1].setComponents(c+a,f+l,g+p,b+_).normalize(),r[2].setComponents(c+o,f+u,g+m,b+v).normalize(),r[3].setComponents(c-o,f-u,g-m,b-v).normalize(),n)r[4].setComponents(s,d,h,y).normalize(),r[5].setComponents(c-s,f-d,g-h,b-y).normalize();else if(r[4].setComponents(c-s,f-d,g-h,b-y).normalize(),t===2e3)r[5].setComponents(c+s,f+d,g+h,b+y).normalize();else if(t===2001)r[5].setComponents(s,d,h,y).normalize();else throw Error(`THREE.Frustum.setFromProjectionMatrix(): Invalid coordinate system: `+t);return this}intersectsObject(e){if(e.boundingSphere!==void 0)e.boundingSphere===null&&e.computeBoundingSphere(),hl.copy(e.boundingSphere).applyMatrix4(e.matrixWorld);else{let t=e.geometry;t.boundingSphere===null&&t.computeBoundingSphere(),hl.copy(t.boundingSphere).applyMatrix4(e.matrixWorld)}return this.intersectsSphere(hl)}intersectsSprite(e){return hl.center.set(0,0,0),hl.radius=.7071067811865476+gl.distanceTo(e.center),hl.applyMatrix4(e.matrixWorld),this.intersectsSphere(hl)}intersectsSphere(e){let t=this.planes,n=e.center,r=-e.radius;for(let e=0;e<6;e++)if(t[e].distanceToPoint(n)<r)return!1;return!0}intersectsBox(e){let t=this.planes;for(let n=0;n<6;n++){let r=t[n];if(_l.x=r.normal.x>0?e.max.x:e.min.x,_l.y=r.normal.y>0?e.max.y:e.min.y,_l.z=r.normal.z>0?e.max.z:e.min.z,r.distanceToPoint(_l)<0)return!1}return!0}containsPoint(e){let t=this.planes;for(let n=0;n<6;n++)if(t[n].distanceToPoint(e)<0)return!1;return!0}clone(){return new this.constructor().copy(this)}},yl=new Ei,bl=class e{constructor(){this.coordinateSystem=_r,this._frustums=[],this._count=0}setFromArrayCamera(e){let t=e.cameras,n=this._frustums;for(let e=0;e<t.length;e++){let r=t[e];yl.multiplyMatrices(r.projectionMatrix,r.matrixWorldInverse),n[e]===void 0&&(n[e]=new vl),n[e].setFromProjectionMatrix(yl,r.coordinateSystem,r.reversedDepth)}return this._count=t.length,this}getFrustum(e){return this._frustums[e]}intersectsObject(e){let t=this._frustums;for(let n=0;n<this._count;n++)if(t[n].intersectsObject(e))return!0;return!1}intersectsSprite(e){let t=this._frustums;for(let n=0;n<this._count;n++)if(t[n].intersectsSprite(e))return!0;return!1}intersectsSphere(e){let t=this._frustums;for(let n=0;n<this._count;n++)if(t[n].intersectsSphere(e))return!0;return!1}intersectsBox(e){let t=this._frustums;for(let n=0;n<this._count;n++)if(t[n].intersectsBox(e))return!0;return!1}containsPoint(e){let t=this._frustums;for(let n=0;n<this._count;n++)if(t[n].containsPoint(e))return!0;return!1}copy(e){this.coordinateSystem=e.coordinateSystem;let t=this._frustums,n=e._frustums;for(let r=0;r<e._count;r++)t[r]===void 0&&(t[r]=new vl),t[r].copy(n[r]);return this._count=e._count,this}clone(){return new e().copy(this)}},xl=class extends bi{constructor(e=[],t=301,n,r,i,a,o,s,c,l){super(e,t,n,r,i,a,o,s,c,l),this.isCubeTexture=!0,this.flipY=!1}get images(){return this.image}set images(e){this.image=e}},Sl=class extends bi{constructor(e,t,n=nt,r,i,a,o=be,s=be,c,l=dt,u=1){if(l!==1026&&l!==1027)throw Error(`THREE.DepthTexture: format must be either THREE.DepthFormat or THREE.DepthStencilFormat`);super({width:e,height:t,depth:u},r,i,a,o,s,l,n,c),this.isDepthTexture=!0,this.flipY=!1,this.generateMipmaps=!1,this.compareFunction=null}copy(e){return super.copy(e),this.source=new gi(Object.assign({},e.image)),this.compareFunction=e.compareFunction,this}toJSON(e){let t=super.toJSON(e);return t.compareFunction=this.compareFunction,t}},Cl=class extends Sl{constructor(e,t=nt,n=301,r,i,a=be,o=be,s,c=dt){let l={width:e,height:e,depth:1},u=[l,l,l,l,l,l];super(e,e,t,n,r,i,a,o,s,c),this.image=u,this.isCubeDepthTexture=!0,this.isCubeTexture=!0}get images(){return this.image}set images(e){this.image=e}},wl=class extends bi{constructor(e=null){super(),this.sourceTexture=e,this.isExternalTexture=!0}copy(e){return super.copy(e),this.sourceTexture=e.sourceTexture,this}},Tl=class e extends cc{constructor(e=1,t=1,n=1,r=1,i=1,a=1){super(),this.type=`BoxGeometry`,this.parameters={width:e,height:t,depth:n,widthSegments:r,heightSegments:i,depthSegments:a};let o=this;r=Math.floor(r),i=Math.floor(i),a=Math.floor(a);let s=[],c=[],l=[],u=[],d=0,f=0;p(`z`,`y`,`x`,-1,-1,n,t,e,a,i,0),p(`z`,`y`,`x`,1,-1,n,t,-e,a,i,1),p(`x`,`z`,`y`,1,1,e,n,t,r,a,2),p(`x`,`z`,`y`,1,-1,e,n,-t,r,a,3),p(`x`,`y`,`z`,1,-1,e,t,n,r,i,4),p(`x`,`y`,`z`,-1,-1,e,t,-n,r,i,5),this.setIndex(s),this.setAttribute(`position`,new xs(c,3)),this.setAttribute(`normal`,new xs(l,3)),this.setAttribute(`uv`,new xs(u,2));function p(e,t,n,r,i,a,p,m,h,g,_){let v=a/h,y=p/g,b=a/2,x=p/2,S=m/2,C=h+1,w=g+1,T=0,E=0,D=new K;for(let a=0;a<w;a++){let o=a*y-x;for(let s=0;s<C;s++)D[e]=(s*v-b)*r,D[t]=o*i,D[n]=S,c.push(D.x,D.y,D.z),D[e]=0,D[t]=0,D[n]=m>0?1:-1,l.push(D.x,D.y,D.z),u.push(s/h),u.push(1-a/g),T+=1}for(let e=0;e<g;e++)for(let t=0;t<h;t++){let n=d+t+C*e,r=d+t+C*(e+1),i=d+(t+1)+C*(e+1),a=d+(t+1)+C*e;s.push(n,r,a),s.push(r,i,a),E+=6}o.addGroup(f,E,_),f+=E,d+=T}}copy(e){return super.copy(e),this.parameters=Object.assign({},e.parameters),this}static fromJSON(t){return new e(t.width,t.height,t.depth,t.widthSegments,t.heightSegments,t.depthSegments)}},El=class e extends cc{constructor(e=1,t=1,n=1,r=1){super(),this.type=`PlaneGeometry`,this.parameters={width:e,height:t,widthSegments:n,heightSegments:r};let i=e/2,a=t/2,o=Math.floor(n),s=Math.floor(r),c=o+1,l=s+1,u=e/o,d=t/s,f=[],p=[],m=[],h=[];for(let e=0;e<l;e++){let t=e*d-a;for(let n=0;n<c;n++){let r=n*u-i;p.push(r,-t,0),m.push(0,0,1),h.push(n/o),h.push(1-e/s)}}for(let e=0;e<s;e++)for(let t=0;t<o;t++){let n=t+c*e,r=t+c*(e+1),i=t+1+c*(e+1),a=t+1+c*e;f.push(n,r,a),f.push(r,i,a)}this.setIndex(f),this.setAttribute(`position`,new xs(p,3)),this.setAttribute(`normal`,new xs(m,3)),this.setAttribute(`uv`,new xs(h,2))}copy(e){return super.copy(e),this.parameters=Object.assign({},e.parameters),this}static fromJSON(t){return new e(t.width,t.height,t.widthSegments,t.heightSegments)}};function eu(e){let t={};for(let n in e){t[n]={};for(let r in e[n]){let i=e[n][r];if(nu(i))i.isRenderTargetTexture?(H(`UniformsUtils: Textures of render targets cannot be cloned via cloneUniforms() or mergeUniforms().`),t[n][r]=null):t[n][r]=i.clone();else if(Array.isArray(i)){if(nu(i[0])){let e=[];for(let t=0,n=i.length;t<n;t++)e[t]=i[t].clone();t[n][r]=e}else t[n][r]=i.slice()}else t[n][r]=i}}return t}function tu(e){let t={};for(let n=0;n<e.length;n++){let r=eu(e[n]);for(let e in r)t[e]=r[e]}return t}function nu(e){return e&&(e.isColor||e.isMatrix3||e.isMatrix4||e.isVector2||e.isVector3||e.isVector4||e.isTexture||e.isQuaternion)}function ru(e){let t=e.getRenderTarget();return t===null?e.outputColorSpace:t.isXRRenderTarget===!0?t.texture.colorSpace:J.workingColorSpace}var iu={clone:eu,merge:tu},au=`void main() {
	gl_Position = projectionMatrix * modelViewMatrix * vec4( position, 1.0 );
}`,ou=`void main() {
	gl_FragColor = vec4( 1.0, 0.0, 0.0, 1.0 );
}`,su=class extends mc{constructor(e){super(),this.isShaderMaterial=!0,this.type=`ShaderMaterial`,this.defines={},this.uniforms={},this.uniformsGroups=[],this.vertexShader=au,this.fragmentShader=ou,this.linewidth=1,this.wireframe=!1,this.wireframeLinewidth=1,this.fog=!1,this.lights=!1,this.clipping=!1,this.forceSinglePass=!0,this.extensions={clipCullDistance:!1,multiDraw:!1},this.defaultAttributeValues={color:[1,1,1],uv:[0,0],uv1:[0,0]},this.index0AttributeName=void 0,this.uniformsNeedUpdate=!1,this.glslVersion=null,e!==void 0&&this.setValues(e)}copy(e){return super.copy(e),this.fragmentShader=e.fragmentShader,this.vertexShader=e.vertexShader,this.uniforms=eu(e.uniforms),this.uniformsGroups=function(e){let t=[];for(let n=0;n<e.length;n++)t.push(e[n].clone());return t}(e.uniformsGroups),this.defines=Object.assign({},e.defines),this.linewidth=e.linewidth,this.wireframe=e.wireframe,this.wireframeLinewidth=e.wireframeLinewidth,this.fog=e.fog,this.lights=e.lights,this.clipping=e.clipping,this.extensions=Object.assign({},e.extensions),this.glslVersion=e.glslVersion,this.defaultAttributeValues=Object.assign({},e.defaultAttributeValues),this.index0AttributeName=e.index0AttributeName,this.uniformsNeedUpdate=e.uniformsNeedUpdate,this}toJSON(e){let t=super.toJSON(e);t.glslVersion=this.glslVersion,t.uniforms={};for(let n in this.uniforms){let r=this.uniforms[n].value;r&&r.isTexture?t.uniforms[n]={type:`t`,value:r.toJSON(e).uuid}:r&&r.isColor?t.uniforms[n]={type:`c`,value:r.getHex()}:r&&r.isVector2?t.uniforms[n]={type:`v2`,value:r.toArray()}:r&&r.isVector3?t.uniforms[n]={type:`v3`,value:r.toArray()}:r&&r.isVector4?t.uniforms[n]={type:`v4`,value:r.toArray()}:r&&r.isMatrix3?t.uniforms[n]={type:`m3`,value:r.toArray()}:r&&r.isMatrix4?t.uniforms[n]={type:`m4`,value:r.toArray()}:t.uniforms[n]={value:r}}Object.keys(this.defines).length>0&&(t.defines=this.defines),t.vertexShader=this.vertexShader,t.fragmentShader=this.fragmentShader,t.lights=this.lights,t.clipping=this.clipping;let n={};for(let e in this.extensions)this.extensions[e]===!0&&(n[e]=!0);return Object.keys(n).length>0&&(t.extensions=n),t}fromJSON(e,t){if(super.fromJSON(e,t),e.uniforms!==void 0)for(let n in e.uniforms){let r=e.uniforms[n];switch(this.uniforms[n]={},r.type){case`t`:this.uniforms[n].value=t[r.value]||null;break;case`c`:this.uniforms[n].value=new Y().setHex(r.value);break;case`v2`:this.uniforms[n].value=new G().fromArray(r.value);break;case`v3`:this.uniforms[n].value=new K().fromArray(r.value);break;case`v4`:this.uniforms[n].value=new xi().fromArray(r.value);break;case`m3`:this.uniforms[n].value=new q().fromArray(r.value);break;case`m4`:this.uniforms[n].value=new Ei().fromArray(r.value);break;default:this.uniforms[n].value=r.value}}if(e.defines!==void 0&&(this.defines=e.defines),e.vertexShader!==void 0&&(this.vertexShader=e.vertexShader),e.fragmentShader!==void 0&&(this.fragmentShader=e.fragmentShader),e.glslVersion!==void 0&&(this.glslVersion=e.glslVersion),e.extensions!==void 0)for(let t in e.extensions)this.extensions[t]=e.extensions[t];return e.lights!==void 0&&(this.lights=e.lights),e.clipping!==void 0&&(this.clipping=e.clipping),this}},cu=class extends su{constructor(e){super(e),this.isRawShaderMaterial=!0,this.type=`RawShaderMaterial`}},lu=class extends mc{constructor(e){super(),this.isMeshDepthMaterial=!0,this.type=`MeshDepthMaterial`,this.depthPacking=cr,this.map=null,this.alphaMap=null,this.displacementMap=null,this.displacementScale=1,this.displacementBias=0,this.wireframe=!1,this.wireframeLinewidth=1,this.setValues(e)}copy(e){return super.copy(e),this.depthPacking=e.depthPacking,this.map=e.map,this.alphaMap=e.alphaMap,this.displacementMap=e.displacementMap,this.displacementScale=e.displacementScale,this.displacementBias=e.displacementBias,this.wireframe=e.wireframe,this.wireframeLinewidth=e.wireframeLinewidth,this}},uu=class extends mc{constructor(e){super(),this.isMeshDistanceMaterial=!0,this.type=`MeshDistanceMaterial`,this.map=null,this.alphaMap=null,this.displacementMap=null,this.displacementScale=1,this.displacementBias=0,this.setValues(e)}copy(e){return super.copy(e),this.map=e.map,this.alphaMap=e.alphaMap,this.displacementMap=e.displacementMap,this.displacementScale=e.displacementScale,this.displacementBias=e.displacementBias,this}};function du(e,t){return!e||e.constructor===t?e:typeof t.BYTES_PER_ELEMENT==`number`?new t(e):Array.prototype.slice.call(e)}function fu(e){return e!==void 0&&e.inTangents!==void 0&&e.outTangents!==void 0}var pu=class{constructor(e,t,n,r){this.parameterPositions=e,this._cachedIndex=0,this.resultBuffer=r===void 0?new t.constructor(n):r,this.sampleValues=t,this.valueSize=n,this.settings=null,this.DefaultSettings_={}}evaluate(e){let t=this.parameterPositions,n=this._cachedIndex,r=t[n],i=t[n-1];e:{t:{let a;n:{r:if(!(e<r)){for(let a=n+2;;){if(r===void 0){if(e<i)break r;return n=t.length,this._cachedIndex=n,this.copySampleValue_(n-1)}if(n===a)break;if(i=r,r=t[++n],e<r)break t}a=t.length;break n}if(!(e>=i)){let o=t[1];e<o&&(n=2,i=o);for(let a=n-2;;){if(i===void 0)return this._cachedIndex=0,this.copySampleValue_(0);if(n===a)break;if(r=i,i=t[--n-1],e>=i)break t}a=n,n=0;break n}break e}for(;n<a;){let r=n+a>>>1;e<t[r]?a=r:n=r+1}if(r=t[n],(i=t[n-1])===void 0)return this._cachedIndex=0,this.copySampleValue_(0);if(r===void 0)return n=t.length,this._cachedIndex=n,this.copySampleValue_(n-1)}this._cachedIndex=n,this.intervalChanged_(n,i,r)}return this.interpolate_(n,i,e,r)}getSettings_(){return this.settings||this.DefaultSettings_}copySampleValue_(e){let t=this.resultBuffer,n=this.sampleValues,r=this.valueSize,i=e*r;for(let e=0;e!==r;++e)t[e]=n[i+e];return t}interpolate_(){throw Error(`THREE.Interpolant: Call to abstract method.`)}intervalChanged_(){}},mu=class extends pu{constructor(e,t,n,r){super(e,t,n,r),this._weightPrev=-0,this._offsetPrev=-0,this._weightNext=-0,this._offsetNext=-0,this.DefaultSettings_={endingStart:ar,endingEnd:ar}}intervalChanged_(e,t,n){let r=this.parameterPositions,i=e-2,a=e+1,o=r[i],s=r[a];if(o===void 0)switch(this.getSettings_().endingStart){case or:i=e,o=2*t-n;break;case sr:i=r.length-2,o=t+r[i]-r[i+1];break;default:i=e,o=n}if(s===void 0)switch(this.getSettings_().endingEnd){case or:a=e,s=2*n-t;break;case sr:a=1,s=n+r[1]-r[0];break;default:a=e-1,s=t}let c=(n-t)*.5,l=this.valueSize;this._weightPrev=c/(t-o),this._weightNext=c/(s-n),this._offsetPrev=i*l,this._offsetNext=a*l}interpolate_(e,t,n,r){let i=this.resultBuffer,a=this.sampleValues,o=this.valueSize,s=e*o,c=s-o,l=this._offsetPrev,u=this._offsetNext,d=this._weightPrev,f=this._weightNext,p=(n-t)/(r-t),m=p*p,h=m*p,g=-d*h+2*d*m-d*p,_=(1+d)*h+(-1.5-2*d)*m+(-.5+d)*p+1,v=(-1-f)*h+(1.5+f)*m+.5*p,y=f*h-f*m;for(let e=0;e!==o;++e)i[e]=g*a[l+e]+_*a[c+e]+v*a[s+e]+y*a[u+e];return i}},hu=class extends pu{constructor(e,t,n,r){super(e,t,n,r)}interpolate_(e,t,n,r){let i=this.resultBuffer,a=this.sampleValues,o=this.valueSize,s=e*o,c=s-o,l=(n-t)/(r-t),u=1-l;for(let e=0;e!==o;++e)i[e]=a[c+e]*u+a[s+e]*l;return i}},gu=class extends pu{constructor(e,t,n,r){super(e,t,n,r)}interpolate_(e){return this.copySampleValue_(e-1)}},_u=class extends pu{interpolate_(e,t,n,r){let i=this.resultBuffer,a=this.sampleValues,o=this.valueSize,s=e*o,c=s-o,l=this.inTangents,u=this.outTangents;if(!l||!u){let e=(n-t)/(r-t),l=1-e;for(let t=0;t!==o;++t)i[t]=a[c+t]*l+a[s+t]*e;return i}let d=o*2,f=e-1;for(let p=0;p!==o;++p){let o=a[c+p],m=a[s+p],h=f*d+p*2,g=u[h],_=u[h+1],v=e*d+p*2,y=l[v],b=l[v+1],x=bu(n,t,g,y,r);i[p]=vu(x,o,_,b,m)}return i}};function vu(e,t,n,r,i){let a=1-e;return a*a*a*t+3*a*a*e*n+3*a*e*e*r+e*e*e*i}function yu(e,t,n,r,i){let a=1-e;return 3*a*a*(n-t)+6*a*e*(r-n)+3*e*e*(i-r)}function bu(e,t,n,r,i){let a=(e-t)/(i-t);for(let o=0;o<8;o++){let o=vu(a,t,n,r,i)-e;if(Math.abs(o)<1e-10)break;let s=yu(a,t,n,r,i);if(Math.abs(s)<1e-10)break;a=Math.max(0,Math.min(1,a-o/s))}return a}var xu=class{constructor(e,t,n,r){if(e===void 0)throw Error(`THREE.KeyframeTrack: track name is undefined`);if(t===void 0||t.length===0)throw Error(`THREE.KeyframeTrack: no keyframes in track named `+e);this.name=e,this.times=du(t,this.TimeBufferType),this.values=du(n,this.ValueBufferType),this.setInterpolation(r||this.DefaultInterpolation)}static toJSON(e){let t=e.constructor,n;if(t.toJSON!==this.toJSON)n=t.toJSON(e);else{n={name:e.name,times:du(e.times,Array),values:du(e.values,Array)};let t=e.getInterpolation();t!==e.DefaultInterpolation&&(n.interpolation=t),fu(e.settings)&&(n.settings={inTangents:du(e.settings.inTangents,Array),outTangents:du(e.settings.outTangents,Array)})}return n.type=e.ValueTypeName,n}InterpolantFactoryMethodDiscrete(e){return new gu(this.times,this.values,this.getValueSize(),e)}InterpolantFactoryMethodLinear(e){return new hu(this.times,this.values,this.getValueSize(),e)}InterpolantFactoryMethodSmooth(e){return new mu(this.times,this.values,this.getValueSize(),e)}InterpolantFactoryMethodBezier(e){let t=new _u(this.times,this.values,this.getValueSize(),e);return this.settings&&(t.inTangents=this.settings.inTangents,t.outTangents=this.settings.outTangents),t}setInterpolation(e){let t;switch(e){case tr:t=this.InterpolantFactoryMethodDiscrete;break;case nr:t=this.InterpolantFactoryMethodLinear;break;case rr:t=this.InterpolantFactoryMethodSmooth;break;case ir:t=this.InterpolantFactoryMethodBezier}if(t===void 0){let t=`unsupported interpolation for `+this.ValueTypeName+` keyframe track named `+this.name;if(this.createInterpolant===void 0){if(e!==this.DefaultInterpolation)this.setInterpolation(this.DefaultInterpolation);else throw Error(t)}return H(`KeyframeTrack:`,t),this}return this.createInterpolant=t,this}getInterpolation(){switch(this.createInterpolant){case this.InterpolantFactoryMethodDiscrete:return tr;case this.InterpolantFactoryMethodLinear:return nr;case this.InterpolantFactoryMethodSmooth:return rr;case this.InterpolantFactoryMethodBezier:return ir}}getValueSize(){return this.values.length/this.times.length}shift(e){if(e!==0){let t=this.times;for(let n=0,r=t.length;n!==r;++n)t[n]+=e;fu(this.settings)&&(Su(this.settings.inTangents,e),Su(this.settings.outTangents,e))}return this}scale(e){if(e!==1){let t=this.times;for(let n=0,r=t.length;n!==r;++n)t[n]*=e;fu(this.settings)&&(Cu(this.settings.inTangents,e),Cu(this.settings.outTangents,e))}return this}trim(e,t){let n=this.times,r=n.length,i=0,a=r-1;for(;i!==r&&n[i]<e;)++i;for(;a!==-1&&n[a]>t;)--a;if(++a,i!==0||a!==r){i>=a&&(a=Math.max(a,1),i=a-1);let e=this.getValueSize();this.times=n.slice(i,a),this.values=this.values.slice(i*e,a*e)}return this}validate(){let e=!0,t=this.getValueSize();t-Math.floor(t)!==0&&(U(`KeyframeTrack: Invalid value size in track.`,this),e=!1);let n=this.times,r=this.values,i=n.length;i===0&&(U(`KeyframeTrack: Track is empty.`,this),e=!1);let a=null;for(let t=0;t!==i;t++){let r=n[t];if(typeof r==`number`&&isNaN(r)){U(`KeyframeTrack: Time is not a valid number.`,this,t,r),e=!1;break}if(a!==null&&a>r){U(`KeyframeTrack: Out of order keys.`,this,t,r,a),e=!1;break}a=r}if(r!==void 0&&ArrayBuffer.isView(r)&&!(r instanceof DataView))for(let t=0,n=r.length;t!==n;++t){let n=r[t];if(isNaN(n)){U(`KeyframeTrack: Value is not a valid number.`,this,t,n),e=!1;break}}return e}optimize(){let e=this.times.slice(),t=this.values.slice(),n=this.getValueSize(),r=this.getInterpolation()===rr,i=e.length-1,a=1;for(let o=1;o<i;++o){let i=!1,s=e[o];if(s!==e[o+1]&&(o!==1||s!==e[0])){if(r)i=!0;else{let e=o*n,r=e-n,a=e+n;for(let o=0;o!==n;++o){let n=t[e+o];if(n!==t[r+o]||n!==t[a+o]){i=!0;break}}}}if(i){if(o!==a){e[a]=e[o];let r=o*n,i=a*n;for(let e=0;e!==n;++e)t[i+e]=t[r+e]}++a}}if(i>0){e[a]=e[i];for(let e=i*n,r=a*n,o=0;o!==n;++o)t[r+o]=t[e+o];++a}return a===e.length?(this.times=e,this.values=t):(this.times=e.slice(0,a),this.values=t.slice(0,a*n)),this}clone(){let e=this.times.slice(),t=this.values.slice(),n=new this.constructor(this.name,e,t);return n.createInterpolant=this.createInterpolant,fu(this.settings)&&(n.settings={inTangents:this.settings.inTangents.slice(),outTangents:this.settings.outTangents.slice()}),n}};function Su(e,t){for(let n=0,r=e.length;n!==r;n+=2)e[n]+=t}function Cu(e,t){for(let n=0,r=e.length;n!==r;n+=2)e[n]*=t}xu.prototype.ValueTypeName=``,xu.prototype.TimeBufferType=Float32Array,xu.prototype.ValueBufferType=Float32Array,xu.prototype.DefaultInterpolation=nr;var wu=class extends xu{constructor(e,t,n){super(e,t,n)}};wu.prototype.ValueTypeName=`bool`,wu.prototype.ValueBufferType=Array,wu.prototype.DefaultInterpolation=tr,wu.prototype.InterpolantFactoryMethodLinear=void 0,wu.prototype.InterpolantFactoryMethodSmooth=void 0;var Tu=class extends xu{constructor(e,t,n,r){super(e,t,n,r)}};Tu.prototype.ValueTypeName=`color`;var Eu=class extends xu{constructor(e,t,n,r){super(e,t,n,r)}};Eu.prototype.ValueTypeName=`number`;var ed=class extends pu{constructor(e,t,n,r){super(e,t,n,r)}interpolate_(e,t,n,r){let i=this.resultBuffer,a=this.sampleValues,o=this.valueSize,s=(n-t)/(r-t),c=e*o;for(let e=c+o;c!==e;c+=4)ai.slerpFlat(i,0,a,c-o,a,c,s);return i}},td=class extends xu{constructor(e,t,n,r){super(e,t,n,r)}InterpolantFactoryMethodLinear(e){return new ed(this.times,this.values,this.getValueSize(),e)}};td.prototype.ValueTypeName=`quaternion`,td.prototype.InterpolantFactoryMethodSmooth=void 0;var nd=class extends xu{constructor(e,t,n){super(e,t,n)}};nd.prototype.ValueTypeName=`string`,nd.prototype.ValueBufferType=Array,nd.prototype.DefaultInterpolation=tr,nd.prototype.InterpolantFactoryMethodLinear=void 0,nd.prototype.InterpolantFactoryMethodSmooth=void 0;var rd=class extends xu{constructor(e,t,n,r){super(e,t,n,r)}};rd.prototype.ValueTypeName=`vector`;var id=new K,ad=new ai,od=new K,sd=class extends to{constructor(){super(),this.isCamera=!0,this.type=`Camera`,this.matrixWorldInverse=new Ei,this.projectionMatrix=new Ei,this.projectionMatrixInverse=new Ei,this.coordinateSystem=_r,this._reversedDepth=!1}get reversedDepth(){return this._reversedDepth}copy(e,t){return super.copy(e,t),this.matrixWorldInverse.copy(e.matrixWorldInverse),this.projectionMatrix.copy(e.projectionMatrix),this.projectionMatrixInverse.copy(e.projectionMatrixInverse),this.coordinateSystem=e.coordinateSystem,this}getWorldDirection(e){return super.getWorldDirection(e).negate()}updateMatrixWorld(e){super.updateMatrixWorld(e),this.matrixWorld.decompose(id,ad,od),od.x===1&&od.y===1&&od.z===1?this.matrixWorldInverse.copy(this.matrixWorld).invert():this.matrixWorldInverse.compose(id,ad,od.set(1,1,1)).invert()}updateWorldMatrix(e,t,n=!1){let r=super.updateWorldMatrix(e,t,n);return this.matrixWorld.decompose(id,ad,od),od.x===1&&od.y===1&&od.z===1?this.matrixWorldInverse.copy(this.matrixWorld).invert():this.matrixWorldInverse.compose(id,ad,od.set(1,1,1)).invert(),r}clone(){return new this.constructor().copy(this)}},cd=new K,ld=new G,ud=new G,dd=class extends sd{constructor(e=50,t=1,n=.1,r=2e3){super(),this.isPerspectiveCamera=!0,this.type=`PerspectiveCamera`,this.fov=e,this.zoom=1,this.near=n,this.far=r,this.focus=10,this.aspect=t,this.view=null,this.filmGauge=35,this.filmOffset=0,this.updateProjectionMatrix()}copy(e,t){return super.copy(e,t),this.fov=e.fov,this.zoom=e.zoom,this.near=e.near,this.far=e.far,this.focus=e.focus,this.aspect=e.aspect,this.view=e.view===null?null:Object.assign({},e.view),this.filmGauge=e.filmGauge,this.filmOffset=e.filmOffset,this}setFocalLength(e){let t=.5*this.getFilmHeight()/e;this.fov=ei*2*Math.atan(t),this.updateProjectionMatrix()}getFocalLength(){let e=Math.tan(Er*.5*this.fov);return .5*this.getFilmHeight()/e}getEffectiveFOV(){return ei*2*Math.atan(Math.tan(Er*.5*this.fov)/this.zoom)}getFilmWidth(){return this.filmGauge*Math.min(this.aspect,1)}getFilmHeight(){return this.filmGauge/Math.max(this.aspect,1)}getViewBounds(e,t,n){cd.set(-1,-1,.5).applyMatrix4(this.projectionMatrixInverse),t.set(cd.x,cd.y).multiplyScalar(-e/cd.z),cd.set(1,1,.5).applyMatrix4(this.projectionMatrixInverse),n.set(cd.x,cd.y).multiplyScalar(-e/cd.z)}getViewSize(e,t){return this.getViewBounds(e,ld,ud),t.subVectors(ud,ld)}setViewOffset(e,t,n,r,i,a){this.aspect=e/t,this.view===null&&(this.view={enabled:!0,fullWidth:1,fullHeight:1,offsetX:0,offsetY:0,width:1,height:1}),this.view.enabled=!0,this.view.fullWidth=e,this.view.fullHeight=t,this.view.offsetX=n,this.view.offsetY=r,this.view.width=i,this.view.height=a,this.updateProjectionMatrix()}clearViewOffset(){this.view!==null&&(this.view.enabled=!1),this.updateProjectionMatrix()}updateProjectionMatrix(){let e=this.near,t=e*Math.tan(Er*.5*this.fov)/this.zoom,n=2*t,r=this.aspect*n,i=-.5*r,a=this.view;if(this.view!==null&&this.view.enabled){let e=a.fullWidth,o=a.fullHeight;i+=a.offsetX*r/e,t-=a.offsetY*n/o,r*=a.width/e,n*=a.height/o}let o=this.filmOffset;o!==0&&(i+=e*o/this.getFilmWidth()),this.projectionMatrix.makePerspective(i,i+r,t,t-n,e,this.far,this.coordinateSystem,this.reversedDepth),this.projectionMatrixInverse.copy(this.projectionMatrix).invert()}toJSON(e){let t=super.toJSON(e);return t.object.fov=this.fov,t.object.zoom=this.zoom,t.object.near=this.near,t.object.far=this.far,t.object.focus=this.focus,t.object.aspect=this.aspect,this.view!==null&&(t.object.view=Object.assign({},this.view)),t.object.filmGauge=this.filmGauge,t.object.filmOffset=this.filmOffset,t}},fd=class extends sd{constructor(e=-1,t=1,n=1,r=-1,i=.1,a=2e3){super(),this.isOrthographicCamera=!0,this.type=`OrthographicCamera`,this.zoom=1,this.view=null,this.left=e,this.right=t,this.top=n,this.bottom=r,this.near=i,this.far=a,this.updateProjectionMatrix()}copy(e,t){return super.copy(e,t),this.left=e.left,this.right=e.right,this.top=e.top,this.bottom=e.bottom,this.near=e.near,this.far=e.far,this.zoom=e.zoom,this.view=e.view===null?null:Object.assign({},e.view),this}setViewOffset(e,t,n,r,i,a){this.view===null&&(this.view={enabled:!0,fullWidth:1,fullHeight:1,offsetX:0,offsetY:0,width:1,height:1}),this.view.enabled=!0,this.view.fullWidth=e,this.view.fullHeight=t,this.view.offsetX=n,this.view.offsetY=r,this.view.width=i,this.view.height=a,this.updateProjectionMatrix()}clearViewOffset(){this.view!==null&&(this.view.enabled=!1),this.updateProjectionMatrix()}updateProjectionMatrix(){let e=(this.right-this.left)/(2*this.zoom),t=(this.top-this.bottom)/(2*this.zoom),n=(this.right+this.left)/2,r=(this.top+this.bottom)/2,i=n-e,a=n+e,o=r+t,s=r-t;if(this.view!==null&&this.view.enabled){let e=(this.right-this.left)/this.view.fullWidth/this.zoom,t=(this.top-this.bottom)/this.view.fullHeight/this.zoom;i+=e*this.view.offsetX,a=i+e*this.view.width,o-=t*this.view.offsetY,s=o-t*this.view.height}this.projectionMatrix.makeOrthographic(i,a,o,s,this.near,this.far,this.coordinateSystem,this.reversedDepth),this.projectionMatrixInverse.copy(this.projectionMatrix).invert()}toJSON(e){let t=super.toJSON(e);return t.object.zoom=this.zoom,t.object.left=this.left,t.object.right=this.right,t.object.top=this.top,t.object.bottom=this.bottom,t.object.near=this.near,t.object.far=this.far,this.view!==null&&(t.object.view=Object.assign({},this.view)),t}},pd=class extends cc{constructor(){super(),this.isInstancedBufferGeometry=!0,this.type=`InstancedBufferGeometry`,this.instanceCount=1/0}copy(e){return super.copy(e),this.instanceCount=e.instanceCount,this}toJSON(){let e=super.toJSON();return e.instanceCount=this.instanceCount,e.isInstancedBufferGeometry=!0,e}},md=-90,hd=1,gd=class extends to{constructor(e,t,n){super(),this.type=`CubeCamera`,this.renderTarget=n,this.coordinateSystem=null,this.activeMipmapLevel=0;let r=new dd(md,hd,e,t);r.layers=this.layers,this.add(r);let i=new dd(md,hd,e,t);i.layers=this.layers,this.add(i);let a=new dd(md,hd,e,t);a.layers=this.layers,this.add(a);let o=new dd(md,hd,e,t);o.layers=this.layers,this.add(o);let s=new dd(md,hd,e,t);s.layers=this.layers,this.add(s);let c=new dd(md,hd,e,t);c.layers=this.layers,this.add(c)}updateCoordinateSystem(){let e=this.coordinateSystem,t=this.children.concat(),[n,r,i,a,o,s]=t;for(let e of t)this.remove(e);if(e===2e3)n.up.set(0,1,0),n.lookAt(1,0,0),r.up.set(0,1,0),r.lookAt(-1,0,0),i.up.set(0,0,-1),i.lookAt(0,1,0),a.up.set(0,0,1),a.lookAt(0,-1,0),o.up.set(0,1,0),o.lookAt(0,0,1),s.up.set(0,1,0),s.lookAt(0,0,-1);else if(e===2001)n.up.set(0,-1,0),n.lookAt(-1,0,0),r.up.set(0,-1,0),r.lookAt(1,0,0),i.up.set(0,0,1),i.lookAt(0,1,0),a.up.set(0,0,-1),a.lookAt(0,-1,0),o.up.set(0,-1,0),o.lookAt(0,0,1),s.up.set(0,-1,0),s.lookAt(0,0,-1);else throw Error(`THREE.CubeCamera.updateCoordinateSystem(): Invalid coordinate system: `+e);for(let e of t)this.add(e),e.updateMatrixWorld()}update(e,t){this.parent===null&&this.updateMatrixWorld();let{renderTarget:n,activeMipmapLevel:r}=this;this.coordinateSystem!==e.coordinateSystem&&(this.coordinateSystem=e.coordinateSystem,this.updateCoordinateSystem());let[i,a,o,s,c,l]=this.children,u=e.getRenderTarget(),d=e.getActiveCubeFace(),f=e.getActiveMipmapLevel(),p=e.xr.enabled;e.xr.enabled=!1;let m=n.texture.mipmapsAutoUpdate;n.texture.mipmapsAutoUpdate=!1;let h=!1;h=e.isWebGLRenderer===!0?e.state.buffers.depth.getReversed():e.reversedDepthBuffer,e.setRenderTarget(n,0,r),h&&e.autoClear===!1&&e.clearDepth(),e.render(t,i),e.setRenderTarget(n,1,r),h&&e.autoClear===!1&&e.clearDepth(),e.render(t,a),e.setRenderTarget(n,2,r),h&&e.autoClear===!1&&e.clearDepth(),e.render(t,o),e.setRenderTarget(n,3,r),h&&e.autoClear===!1&&e.clearDepth(),e.render(t,s),e.setRenderTarget(n,4,r),h&&e.autoClear===!1&&e.clearDepth(),e.render(t,c),n.texture.mipmapsAutoUpdate=m,e.setRenderTarget(n,5,r),h&&e.autoClear===!1&&e.clearDepth(),e.render(t,l),e.setRenderTarget(u,d,f),e.xr.enabled=p,n.texture.needsPMREMUpdate=!0}},_d=class extends dd{constructor(e=[]){super(),this.isArrayCamera=!0,this.isMultiViewCamera=!1,this.cameras=e,this.perCameraFrustumCulled=!1}},vd=RegExp(`[\\[\\]\\.:\\/]`,`g`),yd=`[^\\[\\]\\.:\\/]`,bd=`((?:WC+[\\/:])*)`.replace(`WC`,yd),xd=`(?:\\.(WC+)(?:\\[(.+)\\])?)?`.replace(`WC`,yd),Sd=`\\.(WC+)(?:\\[(.+)\\])?`.replace(`WC`,yd),Cd=RegExp(`^`+bd+`([^\\[\\]:\\/]+)?`+xd+Sd+`$`),wd=[`material`,`materials`,`bones`,`map`],Td=[`__proto__`,`constructor`,`prototype`],Ed=class{constructor(e,t,n){let r=n||ef.parseTrackName(t);this._targetGroup=e,this._bindings=e.subscribe_(t,r)}getValue(e,t){this.bind();let n=this._targetGroup.nCachedObjects_,r=this._bindings[n];r!==void 0&&r.getValue(e,t)}setValue(e,t){let n=this._bindings;for(let r=this._targetGroup.nCachedObjects_,i=n.length;r!==i;++r)n[r].setValue(e,t)}bind(){let e=this._bindings;for(let t=this._targetGroup.nCachedObjects_,n=e.length;t!==n;++t)e[t].bind()}unbind(){let e=this._bindings;for(let t=this._targetGroup.nCachedObjects_,n=e.length;t!==n;++t)e[t].unbind()}},ef=class e{constructor(t,n,r){this.path=n,this.parsedPath=r||e.parseTrackName(n),this.node=e.findNode(t,this.parsedPath.nodeName),this.rootNode=t,this.getValue=this._getValue_unbound,this.setValue=this._setValue_unbound}static create(t,n,r){return t&&t.isAnimationObjectGroup?new e.Composite(t,n,r):new e(t,n,r)}static sanitizeNodeName(e){return e.replace(/\s/g,`_`).replace(vd,``)}static parseTrackName(e){let t=Cd.exec(e);if(t===null)throw Error(`THREE.PropertyBinding: Cannot parse trackName: `+e);let n={nodeName:t[2],objectName:t[3],objectIndex:t[4],propertyName:t[5],propertyIndex:t[6]},r=n.nodeName&&n.nodeName.lastIndexOf(`.`);if(r!==void 0&&r!==-1){let e=n.nodeName.substring(r+1);wd.indexOf(e)!==-1&&(n.nodeName=n.nodeName.substring(0,r),n.objectName=e)}if(n.propertyName===null||n.propertyName.length===0)throw Error(`THREE.PropertyBinding: can not parse propertyName from trackName: `+e);return n}static findNode(e,t){if(t===void 0||t===``||t===`.`||t===-1||t===e.name||t===e.uuid)return e;if(e.skeleton){let n=e.skeleton.getBoneByName(t);if(n!==void 0)return n}if(e.children){let n=function(e){for(let r=0;r<e.length;r++){let i=e[r];if(i.name===t||i.uuid===t)return i;let a=n(i.children);if(a)return a}return null},r=n(e.children);if(r)return r}return null}_getValue_unavailable(){}_setValue_unavailable(){}_getValue_direct(e,t){e[t]=this.targetObject[this.propertyName]}_getValue_array(e,t){let n=this.resolvedProperty;for(let r=0,i=n.length;r!==i;++r)e[t++]=n[r]}_getValue_arrayElement(e,t){e[t]=this.resolvedProperty[this.propertyIndex]}_getValue_toArray(e,t){this.resolvedProperty.toArray(e,t)}_setValue_direct(e,t){this.targetObject[this.propertyName]=e[t]}_setValue_direct_setNeedsUpdate(e,t){this.targetObject[this.propertyName]=e[t],this.targetObject.needsUpdate=!0}_setValue_direct_setMatrixWorldNeedsUpdate(e,t){this.targetObject[this.propertyName]=e[t],this.targetObject.matrixWorldNeedsUpdate=!0}_setValue_array(e,t){let n=this.resolvedProperty;for(let r=0,i=n.length;r!==i;++r)n[r]=e[t++]}_setValue_array_setNeedsUpdate(e,t){let n=this.resolvedProperty;for(let r=0,i=n.length;r!==i;++r)n[r]=e[t++];this.targetObject.needsUpdate=!0}_setValue_array_setMatrixWorldNeedsUpdate(e,t){let n=this.resolvedProperty;for(let r=0,i=n.length;r!==i;++r)n[r]=e[t++];this.targetObject.matrixWorldNeedsUpdate=!0}_setValue_arrayElement(e,t){this.resolvedProperty[this.propertyIndex]=e[t]}_setValue_arrayElement_setNeedsUpdate(e,t){this.resolvedProperty[this.propertyIndex]=e[t],this.targetObject.needsUpdate=!0}_setValue_arrayElement_setMatrixWorldNeedsUpdate(e,t){this.resolvedProperty[this.propertyIndex]=e[t],this.targetObject.matrixWorldNeedsUpdate=!0}_setValue_fromArray(e,t){this.resolvedProperty.fromArray(e,t)}_setValue_fromArray_setNeedsUpdate(e,t){this.resolvedProperty.fromArray(e,t),this.targetObject.needsUpdate=!0}_setValue_fromArray_setMatrixWorldNeedsUpdate(e,t){this.resolvedProperty.fromArray(e,t),this.targetObject.matrixWorldNeedsUpdate=!0}_getValue_unbound(e,t){this.bind(),this.getValue(e,t)}_setValue_unbound(e,t){this.bind(),this.setValue(e,t)}bind(){let t=this.node,n=this.parsedPath,r=n.objectName,i=n.propertyName,a=n.propertyIndex;if(t||(t=e.findNode(this.rootNode,n.nodeName),this.node=t),this.getValue=this._getValue_unavailable,this.setValue=this._setValue_unavailable,!t){H(`PropertyBinding: No target node found for track: `+this.path+`.`);return}if(Td.includes(r)||Td.includes(n.objectIndex)||Td.includes(i)||Td.includes(a)){U(`PropertyBinding: Can not bind to unsafe property for track: `+this.path+`.`);return}if(r){let e=n.objectIndex;switch(r){case`materials`:if(!t.material){U(`PropertyBinding: Can not bind to material as node does not have a material.`,this);return}if(!t.material.materials){U(`PropertyBinding: Can not bind to material.materials as node.material does not have a materials array.`,this);return}t=t.material.materials;break;case`bones`:if(!t.skeleton){U(`PropertyBinding: Can not bind to bones as node does not have a skeleton.`,this);return}t=t.skeleton.bones;for(let n=0;n<t.length;n++)if(t[n].name===e){e=n;break}break;case`map`:if(`map`in t){t=t.map;break}if(!t.material){U(`PropertyBinding: Can not bind to material as node does not have a material.`,this);return}if(!t.material.map){U(`PropertyBinding: Can not bind to material.map as node.material does not have a map.`,this);return}t=t.material.map;break;default:if(t[r]===void 0){U(`PropertyBinding: Can not bind to objectName of node undefined.`,this);return}t=t[r]}if(e!==void 0){if(t[e]===void 0){U(`PropertyBinding: Trying to bind to objectIndex of objectName, but is undefined.`,this,t);return}t=t[e]}}let o=t[i];if(o===void 0){U(`PropertyBinding: Trying to update property for track: `+n.nodeName+`.`+i+` but it wasn't found.`,t);return}let s=this.Versioning.None;this.targetObject=t,t.isMaterial===!0?s=this.Versioning.NeedsUpdate:t.isObject3D===!0&&(s=this.Versioning.MatrixWorldNeedsUpdate);let c=this.BindingType.Direct;if(a!==void 0){if(i===`morphTargetInfluences`){if(!t.geometry){U(`PropertyBinding: Can not bind to morphTargetInfluences because node does not have a geometry.`,this);return}if(!t.geometry.morphAttributes){U(`PropertyBinding: Can not bind to morphTargetInfluences because node does not have a geometry.morphAttributes.`,this);return}t.morphTargetDictionary[a]!==void 0&&(a=t.morphTargetDictionary[a])}if(o[a]===void 0){U(`PropertyBinding: Trying to update property index for track: `+this.path+` but it wasn't found.`,t);return}c=this.BindingType.ArrayElement,this.resolvedProperty=o,this.propertyIndex=a}else o.fromArray!==void 0&&o.toArray!==void 0?(c=this.BindingType.HasFromToArray,this.resolvedProperty=o):Array.isArray(o)?(c=this.BindingType.EntireArray,this.resolvedProperty=o):this.propertyName=i;this.getValue=this.GetterByBindingType[c],this.setValue=this.SetterByBindingTypeAndVersioning[c][s]}unbind(){this.node=null,this.getValue=this._getValue_unbound,this.setValue=this._setValue_unbound}};function tf(e,t,n,r){let i=function(e){switch(e){case Te:case Ee:return{byteLength:1,components:1};case tt:case et:case it:return{byteLength:2,components:1};case at:case ot:return{byteLength:2,components:4};case nt:case z:case rt:return{byteLength:4,components:1};case B:case V:return{byteLength:4,components:3}}throw Error(`THREE.TextureUtils: Unknown texture type ${e}.`)}(r);switch(n){case ct:return e*t;case pt:case mt:return e*t/i.components*i.byteLength;case ht:case gt:return e*t*2/i.components*i.byteLength;case lt:return e*t*3/i.components*i.byteLength;case ut:case _t:return e*t*4/i.components*i.byteLength;case vt:case yt:return Math.floor((e+3)/4)*Math.floor((t+3)/4)*8;case bt:case xt:return Math.floor((e+3)/4)*Math.floor((t+3)/4)*16;case Ct:case Tt:return Math.max(e,16)*Math.max(t,8)/4;case St:case wt:return Math.max(e,8)*Math.max(t,8)/2;case Et:case en:case nn:case rn:return Math.floor((e+3)/4)*Math.floor((t+3)/4)*8;case tn:case an:case on:case sn:return Math.floor((e+3)/4)*Math.floor((t+3)/4)*16;case cn:return Math.floor((e+4)/5)*Math.floor((t+3)/4)*16;case ln:return Math.floor((e+4)/5)*Math.floor((t+4)/5)*16;case un:return Math.floor((e+5)/6)*Math.floor((t+4)/5)*16;case dn:return Math.floor((e+5)/6)*Math.floor((t+5)/6)*16;case fn:return Math.floor((e+7)/8)*Math.floor((t+4)/5)*16;case pn:return Math.floor((e+7)/8)*Math.floor((t+5)/6)*16;case mn:return Math.floor((e+7)/8)*Math.floor((t+7)/8)*16;case hn:return Math.floor((e+9)/10)*Math.floor((t+4)/5)*16;case gn:return Math.floor((e+9)/10)*Math.floor((t+5)/6)*16;case _n:return Math.floor((e+9)/10)*Math.floor((t+7)/8)*16;case vn:return Math.floor((e+9)/10)*Math.floor((t+9)/10)*16;case yn:return Math.floor((e+11)/12)*Math.floor((t+9)/10)*16;case bn:return Math.floor((e+11)/12)*Math.floor((t+11)/12)*16;case xn:case Sn:case Cn:return Math.ceil(e/4)*Math.ceil(t/4)*16;case wn:case Tn:return Math.ceil(e/4)*Math.ceil(t/4)*8;case En:case er:return Math.ceil(e/4)*Math.ceil(t/4)*16}throw Error(`Unable to determine texture byte length for ${n} format.`)}ef.Composite=Ed,ef.prototype.BindingType={Direct:0,EntireArray:1,ArrayElement:2,HasFromToArray:3},ef.prototype.Versioning={None:0,NeedsUpdate:1,MatrixWorldNeedsUpdate:2},ef.prototype.GetterByBindingType=[ef.prototype._getValue_direct,ef.prototype._getValue_array,ef.prototype._getValue_arrayElement,ef.prototype._getValue_toArray],ef.prototype.SetterByBindingTypeAndVersioning=[[ef.prototype._setValue_direct,ef.prototype._setValue_direct_setNeedsUpdate,ef.prototype._setValue_direct_setMatrixWorldNeedsUpdate],[ef.prototype._setValue_array,ef.prototype._setValue_array_setNeedsUpdate,ef.prototype._setValue_array_setMatrixWorldNeedsUpdate],[ef.prototype._setValue_arrayElement,ef.prototype._setValue_arrayElement_setNeedsUpdate,ef.prototype._setValue_arrayElement_setMatrixWorldNeedsUpdate],[ef.prototype._setValue_fromArray,ef.prototype._setValue_fromArray_setNeedsUpdate,ef.prototype._setValue_fromArray_setMatrixWorldNeedsUpdate]],class{static{this.prototype.isMatrix2=!0}constructor(e,t,n,r){this.elements=[1,0,0,1],e!==void 0&&this.set(e,t,n,r)}identity(){return this.set(1,0,0,1),this}fromArray(e,t=0){for(let n=0;n<4;n++)this.elements[n]=e[n+t];return this}set(e,t,n,r){let i=this.elements;return i[0]=e,i[2]=t,i[1]=n,i[3]=r,this}},typeof __THREE_DEVTOOLS__<`u`&&__THREE_DEVTOOLS__.dispatchEvent(new CustomEvent(`register`,{detail:{revision:`188`}})),typeof window<`u`&&(window.__THREE__?H(`WARNING: Multiple instances of Three.js being imported.`):window.__THREE__=`188`);
/**
* @license
* Copyright 2010-2026 Three.js Authors
* SPDX-License-Identifier: MIT
*/
function nf(){let e=null,t=!1,n=null,r=null;function i(t,a){r=e.requestAnimationFrame(i),n(t,a)}return{start:function(){t!==!0&&n!==null&&e!==null&&(r=e.requestAnimationFrame(i),t=!0)},stop:function(){e!==null&&e.cancelAnimationFrame(r),t=!1},setAnimationLoop:function(e){n=e},setContext:function(t){e=t}}}function rf(e){let t=new WeakMap;function n(e,t){return e.start-t.start}return{get:function(e){return e.isInterleavedBufferAttribute&&(e=e.data),t.get(e)},remove:function(n){n.isInterleavedBufferAttribute&&(n=n.data);let r=t.get(n);r&&(e.deleteBuffer(r.buffer),t.delete(n))},update:function(r,i){if(r.isInterleavedBufferAttribute&&(r=r.data),r.isGLBufferAttribute){let e=t.get(r);(!e||e.version<r.version)&&t.set(r,{buffer:r.buffer,type:r.type,bytesPerElement:r.elementSize,version:r.version});return}let a=t.get(r);if(a===void 0)t.set(r,function(t,n){let r=t.array,i=t.usage,a=r.byteLength,o=e.createBuffer(),s;if(e.bindBuffer(n,o),e.bufferData(n,r,i),t.onUploadCallback(),r instanceof Float32Array)s=e.FLOAT;else if(typeof Float16Array<`u`&&r instanceof Float16Array)s=e.HALF_FLOAT;else if(r instanceof Uint16Array)s=e.UNSIGNED_SHORT;else if(r instanceof Int16Array)s=e.SHORT;else if(r instanceof Uint32Array)s=e.UNSIGNED_INT;else if(r instanceof Int32Array)s=e.INT;else if(r instanceof Int8Array)s=e.BYTE;else if(r instanceof Uint8Array)s=e.UNSIGNED_BYTE;else if(r instanceof Uint8ClampedArray)s=e.UNSIGNED_BYTE;else throw Error(`THREE.WebGLAttributes: Unsupported buffer data format: `+r);return{buffer:o,type:s,bytesPerElement:r.BYTES_PER_ELEMENT,version:t.version,size:a}}(r,i));else if(a.version<r.version){if(a.size!==r.array.byteLength)throw Error(`THREE.WebGLAttributes: The size of the buffer attribute's array buffer does not match the original size. Resizing buffer attributes is not supported.`);(function(t,r,i){let a=r.array,o=r.updateRanges;if(e.bindBuffer(i,t),o.length===0)e.bufferSubData(i,0,a);else{o.sort(n);let t=0;for(let e=1;e<o.length;e++){let n=o[t],r=o[e];r.start<=n.start+n.count+1?n.count=Math.max(n.count,r.start+r.count-n.start):(++t,o[t]=r)}o.length=t+1;for(let t=0,n=o.length;t<n;t++){let n=o[t];e.bufferSubData(i,n.start*a.BYTES_PER_ELEMENT,a,n.start,n.count)}r.clearUpdateRanges()}r.onUploadCallback()})(a.buffer,r,i),a.version=r.version}}}}var X={alphahash_fragment:`#ifdef USE_ALPHAHASH
	if ( diffuseColor.a < getAlphaHashThreshold( vPosition ) ) discard;
#endif`,alphahash_pars_fragment:`#ifdef USE_ALPHAHASH
	const float ALPHA_HASH_SCALE = 0.05;
	float hash2D( vec2 value ) {
		return fract( 1.0e4 * sin( 17.0 * value.x + 0.1 * value.y ) * ( 0.1 + abs( sin( 13.0 * value.y + value.x ) ) ) );
	}
	float hash3D( vec3 value ) {
		return hash2D( vec2( hash2D( value.xy ), value.z ) );
	}
	float getAlphaHashThreshold( vec3 position ) {
		float maxDeriv = max(
			length( dFdx( position.xyz ) ),
			length( dFdy( position.xyz ) )
		);
		float pixScale = 1.0 / ( ALPHA_HASH_SCALE * maxDeriv );
		vec2 pixScales = vec2(
			exp2( floor( log2( pixScale ) ) ),
			exp2( ceil( log2( pixScale ) ) )
		);
		vec2 alpha = vec2(
			hash3D( floor( pixScales.x * position.xyz ) ),
			hash3D( floor( pixScales.y * position.xyz ) )
		);
		float lerpFactor = fract( log2( pixScale ) );
		float x = ( 1.0 - lerpFactor ) * alpha.x + lerpFactor * alpha.y;
		float a = min( lerpFactor, 1.0 - lerpFactor );
		vec3 cases = vec3(
			x * x / ( 2.0 * a * ( 1.0 - a ) ),
			( x - 0.5 * a ) / ( 1.0 - a ),
			1.0 - ( ( 1.0 - x ) * ( 1.0 - x ) / ( 2.0 * a * ( 1.0 - a ) ) )
		);
		float threshold = ( x < ( 1.0 - a ) )
			? ( ( x < a ) ? cases.x : cases.y )
			: cases.z;
		return clamp( threshold , 1.0e-6, 1.0 );
	}
#endif`,alphamap_fragment:`#ifdef USE_ALPHAMAP
	diffuseColor.a *= texture2D( alphaMap, vAlphaMapUv ).g;
#endif`,alphamap_pars_fragment:`#ifdef USE_ALPHAMAP
	uniform sampler2D alphaMap;
#endif`,alphatest_fragment:`#ifdef USE_ALPHATEST
	#ifdef ALPHA_TO_COVERAGE
	diffuseColor.a = smoothstep( alphaTest, alphaTest + fwidth( diffuseColor.a ), diffuseColor.a );
	if ( diffuseColor.a == 0.0 ) discard;
	#else
	if ( diffuseColor.a < alphaTest ) discard;
	#endif
#endif`,alphatest_pars_fragment:`#ifdef USE_ALPHATEST
	uniform float alphaTest;
#endif`,aomap_fragment:`#ifdef USE_AOMAP
	float ambientOcclusion = ( texture2D( aoMap, vAoMapUv ).r - 1.0 ) * aoMapIntensity + 1.0;
	#if defined( STANDARD )
		reflectedLight.indirectDiffuse *= computeMultiBounceOcclusion( ambientOcclusion, material.diffuseContribution );
	#else
		reflectedLight.indirectDiffuse *= ambientOcclusion;
	#endif
	#if defined( USE_CLEARCOAT ) 
		clearcoatSpecularIndirect *= computeSpecularOcclusion( saturate( dot( geometryClearcoatNormal, geometryViewDir ) ), ambientOcclusion, material.clearcoatRoughness );
	#endif
	#if defined( USE_SHEEN ) 
		sheenSpecularIndirect *= ambientOcclusion;
	#endif
	#if defined( STANDARD )
		float dotNV = saturate( dot( geometryNormal, geometryViewDir ) );
		float specularOcclusion = computeSpecularOcclusion( dotNV, ambientOcclusion, material.roughness );
		reflectedLight.indirectSpecular *= computeMultiBounceOcclusion( specularOcclusion, material.specularColorBlended );
	#endif
#endif`,aomap_pars_fragment:`#ifdef USE_AOMAP
	uniform sampler2D aoMap;
	uniform float aoMapIntensity;
#endif`,batching_pars_vertex:`#ifdef USE_BATCHING
	#if ! defined( GL_ANGLE_multi_draw )
	#define gl_DrawID _gl_DrawID
	uniform int _gl_DrawID;
	#endif
	uniform highp sampler2D batchingTexture;
	uniform highp usampler2D batchingIdTexture;
	mat4 getBatchingMatrix( const in float i ) {
		int size = textureSize( batchingTexture, 0 ).x;
		int j = int( i ) * 4;
		int x = j % size;
		int y = j / size;
		vec4 v1 = texelFetch( batchingTexture, ivec2( x, y ), 0 );
		vec4 v2 = texelFetch( batchingTexture, ivec2( x + 1, y ), 0 );
		vec4 v3 = texelFetch( batchingTexture, ivec2( x + 2, y ), 0 );
		vec4 v4 = texelFetch( batchingTexture, ivec2( x + 3, y ), 0 );
		return mat4( v1, v2, v3, v4 );
	}
	float getIndirectIndex( const in int i ) {
		int size = textureSize( batchingIdTexture, 0 ).x;
		int x = i % size;
		int y = i / size;
		return float( texelFetch( batchingIdTexture, ivec2( x, y ), 0 ).r );
	}
#endif
#ifdef USE_BATCHING_COLOR
	uniform sampler2D batchingColorTexture;
	vec4 getBatchingColor( const in float i ) {
		int size = textureSize( batchingColorTexture, 0 ).x;
		int j = int( i );
		int x = j % size;
		int y = j / size;
		return texelFetch( batchingColorTexture, ivec2( x, y ), 0 );
	}
#endif`,batching_vertex:`#ifdef USE_BATCHING
	mat4 batchingMatrix = getBatchingMatrix( getIndirectIndex( gl_DrawID ) );
#endif`,begin_vertex:`vec3 transformed = vec3( position );
#ifdef USE_ALPHAHASH
	vPosition = vec3( position );
#endif`,beginnormal_vertex:`vec3 objectNormal = vec3( normal );
#ifdef USE_TANGENT
	vec3 objectTangent = vec3( tangent.xyz );
#endif`,bsdfs:`float G_BlinnPhong_Implicit( ) {
	return 0.25;
}
float D_BlinnPhong( const in float shininess, const in float dotNH ) {
	return RECIPROCAL_PI * ( shininess * 0.5 + 1.0 ) * pow( dotNH, shininess );
}
vec3 BRDF_BlinnPhong( const in vec3 lightDir, const in vec3 viewDir, const in vec3 normal, const in vec3 specularColor, const in float shininess ) {
	vec3 halfDir = normalize( lightDir + viewDir );
	float dotNH = saturate( dot( normal, halfDir ) );
	float dotVH = saturate( dot( viewDir, halfDir ) );
	vec3 F = F_Schlick( specularColor, 1.0, dotVH );
	float G = G_BlinnPhong_Implicit( );
	float D = D_BlinnPhong( shininess, dotNH );
	return F * ( G * D );
} // validated`,iridescence_fragment:`#ifdef USE_IRIDESCENCE
	const mat3 XYZ_TO_REC709 = mat3(
		 3.2404542, -0.9692660,  0.0556434,
		-1.5371385,  1.8760108, -0.2040259,
		-0.4985314,  0.0415560,  1.0572252
	);
	vec3 Fresnel0ToIor( vec3 fresnel0 ) {
		vec3 sqrtF0 = sqrt( fresnel0 );
		return ( vec3( 1.0 ) + sqrtF0 ) / ( vec3( 1.0 ) - sqrtF0 );
	}
	vec3 IorToFresnel0( vec3 transmittedIor, float incidentIor ) {
		return pow2( ( transmittedIor - vec3( incidentIor ) ) / ( transmittedIor + vec3( incidentIor ) ) );
	}
	float IorToFresnel0( float transmittedIor, float incidentIor ) {
		return pow2( ( transmittedIor - incidentIor ) / ( transmittedIor + incidentIor ));
	}
	vec3 evalSensitivity( float OPD, vec3 shift ) {
		float phase = 2.0 * PI * OPD * 1.0e-9;
		vec3 val = vec3( 5.4856e-13, 4.4201e-13, 5.2481e-13 );
		vec3 pos = vec3( 1.6810e+06, 1.7953e+06, 2.2084e+06 );
		vec3 var = vec3( 4.3278e+09, 9.3046e+09, 6.6121e+09 );
		vec3 xyz = val * sqrt( 2.0 * PI * var ) * cos( pos * phase + shift ) * exp( - pow2( phase ) * var );
		xyz.x += 9.7470e-14 * sqrt( 2.0 * PI * 4.5282e+09 ) * cos( 2.2399e+06 * phase + shift[ 0 ] ) * exp( - 4.5282e+09 * pow2( phase ) );
		xyz /= 1.0685e-7;
		vec3 rgb = XYZ_TO_REC709 * xyz;
		return rgb;
	}
	vec3 evalIridescence( float outsideIOR, float eta2, float cosTheta1, float thinFilmThickness, vec3 baseF0 ) {
		vec3 I;
		float iridescenceIOR = mix( outsideIOR, eta2, smoothstep( 0.0, 0.03, thinFilmThickness ) );
		float sinTheta2Sq = pow2( outsideIOR / iridescenceIOR ) * ( 1.0 - pow2( cosTheta1 ) );
		float cosTheta2Sq = 1.0 - sinTheta2Sq;
		if ( cosTheta2Sq < 0.0 ) {
			return vec3( 1.0 );
		}
		float cosTheta2 = sqrt( cosTheta2Sq );
		float R0 = IorToFresnel0( iridescenceIOR, outsideIOR );
		float R12 = F_Schlick( R0, 1.0, cosTheta1 );
		float T121 = 1.0 - R12;
		float phi12 = 0.0;
		if ( iridescenceIOR < outsideIOR ) phi12 = PI;
		float phi21 = PI - phi12;
		vec3 baseIOR = Fresnel0ToIor( clamp( baseF0, 0.0, 0.9999 ) );		vec3 R1 = IorToFresnel0( baseIOR, iridescenceIOR );
		vec3 R23 = F_Schlick( R1, 1.0, cosTheta2 );
		vec3 phi23 = vec3( 0.0 );
		if ( baseIOR[ 0 ] < iridescenceIOR ) phi23[ 0 ] = PI;
		if ( baseIOR[ 1 ] < iridescenceIOR ) phi23[ 1 ] = PI;
		if ( baseIOR[ 2 ] < iridescenceIOR ) phi23[ 2 ] = PI;
		float OPD = 2.0 * iridescenceIOR * thinFilmThickness * cosTheta2;
		vec3 phi = vec3( phi21 ) + phi23;
		vec3 R123 = clamp( R12 * R23, 1e-5, 0.9999 );
		vec3 r123 = sqrt( R123 );
		vec3 Rs = pow2( T121 ) * R23 / ( vec3( 1.0 ) - R123 );
		vec3 C0 = R12 + Rs;
		I = C0;
		vec3 Cm = Rs - T121;
		for ( int m = 1; m <= 2; ++ m ) {
			Cm *= r123;
			vec3 Sm = 2.0 * evalSensitivity( float( m ) * OPD, float( m ) * phi );
			I += Cm * Sm;
		}
		return max( I, vec3( 0.0 ) );
	}
#endif`,bumpmap_pars_fragment:`#ifdef USE_BUMPMAP
	uniform sampler2D bumpMap;
	uniform float bumpScale;
	vec2 dHdxy_fwd() {
		vec2 dSTdx = dFdx( vBumpMapUv );
		vec2 dSTdy = dFdy( vBumpMapUv );
		float Hll = bumpScale * texture2D( bumpMap, vBumpMapUv ).x;
		float dBx = bumpScale * texture2D( bumpMap, vBumpMapUv + dSTdx ).x - Hll;
		float dBy = bumpScale * texture2D( bumpMap, vBumpMapUv + dSTdy ).x - Hll;
		return vec2( dBx, dBy );
	}
	vec3 perturbNormalArb( vec3 surf_pos, vec3 surf_norm, vec2 dHdxy, float faceDirection ) {
		vec3 vSigmaX = normalize( dFdx( surf_pos.xyz ) );
		vec3 vSigmaY = normalize( dFdy( surf_pos.xyz ) );
		vec3 vN = surf_norm;
		vec3 R1 = cross( vSigmaY, vN );
		vec3 R2 = cross( vN, vSigmaX );
		float fDet = dot( vSigmaX, R1 ) * faceDirection;
		vec3 vGrad = sign( fDet ) * ( dHdxy.x * R1 + dHdxy.y * R2 );
		return normalize( abs( fDet ) * surf_norm - vGrad );
	}
#endif`,clipping_planes_fragment:`#if NUM_CLIPPING_PLANES > 0
	vec4 plane;
	#ifdef ALPHA_TO_COVERAGE
		float distanceToPlane, distanceGradient;
		float clipOpacity = 1.0;
		#pragma unroll_loop_start
		for ( int i = 0; i < UNION_CLIPPING_PLANES; i ++ ) {
			plane = clippingPlanes[ i ];
			distanceToPlane = - dot( vClipPosition, plane.xyz ) + plane.w;
			distanceGradient = fwidth( distanceToPlane ) / 2.0;
			clipOpacity *= smoothstep( - distanceGradient, distanceGradient, distanceToPlane );
			if ( clipOpacity == 0.0 ) discard;
		}
		#pragma unroll_loop_end
		#if UNION_CLIPPING_PLANES < NUM_CLIPPING_PLANES
			float unionClipOpacity = 1.0;
			#pragma unroll_loop_start
			for ( int i = UNION_CLIPPING_PLANES; i < NUM_CLIPPING_PLANES; i ++ ) {
				plane = clippingPlanes[ i ];
				distanceToPlane = - dot( vClipPosition, plane.xyz ) + plane.w;
				distanceGradient = fwidth( distanceToPlane ) / 2.0;
				unionClipOpacity *= 1.0 - smoothstep( - distanceGradient, distanceGradient, distanceToPlane );
			}
			#pragma unroll_loop_end
			clipOpacity *= 1.0 - unionClipOpacity;
		#endif
		diffuseColor.a *= clipOpacity;
		if ( diffuseColor.a == 0.0 ) discard;
	#else
		#pragma unroll_loop_start
		for ( int i = 0; i < UNION_CLIPPING_PLANES; i ++ ) {
			plane = clippingPlanes[ i ];
			if ( dot( vClipPosition, plane.xyz ) > plane.w ) discard;
		}
		#pragma unroll_loop_end
		#if UNION_CLIPPING_PLANES < NUM_CLIPPING_PLANES
			bool clipped = true;
			#pragma unroll_loop_start
			for ( int i = UNION_CLIPPING_PLANES; i < NUM_CLIPPING_PLANES; i ++ ) {
				plane = clippingPlanes[ i ];
				clipped = ( dot( vClipPosition, plane.xyz ) > plane.w ) && clipped;
			}
			#pragma unroll_loop_end
			if ( clipped ) discard;
		#endif
	#endif
#endif`,clipping_planes_pars_fragment:`#if NUM_CLIPPING_PLANES > 0
	varying vec3 vClipPosition;
	uniform vec4 clippingPlanes[ NUM_CLIPPING_PLANES ];
#endif`,clipping_planes_pars_vertex:`#if NUM_CLIPPING_PLANES > 0
	varying vec3 vClipPosition;
#endif`,clipping_planes_vertex:`#if NUM_CLIPPING_PLANES > 0
	vClipPosition = - mvPosition.xyz;
#endif`,color_fragment:`#if defined( USE_COLOR ) || defined( USE_COLOR_ALPHA )
	diffuseColor *= vColor;
#endif`,color_pars_fragment:`#if defined( USE_COLOR ) || defined( USE_COLOR_ALPHA )
	varying vec4 vColor;
#endif`,color_pars_vertex:`#if defined( USE_COLOR ) || defined( USE_COLOR_ALPHA ) || defined( USE_INSTANCING_COLOR ) || defined( USE_BATCHING_COLOR )
	varying vec4 vColor;
#endif`,color_vertex:`#if defined( USE_COLOR ) || defined( USE_COLOR_ALPHA ) || defined( USE_INSTANCING_COLOR ) || defined( USE_BATCHING_COLOR )
	vColor = vec4( 1.0 );
#endif
#ifdef USE_COLOR_ALPHA
	vColor *= color;
#elif defined( USE_COLOR )
	vColor.rgb *= color;
#endif
#ifdef USE_INSTANCING_COLOR
	vColor.rgb *= instanceColor.rgb;
#endif
#ifdef USE_BATCHING_COLOR
	vColor *= getBatchingColor( getIndirectIndex( gl_DrawID ) );
#endif`,common:`#define PI 3.141592653589793
#define PI2 6.283185307179586
#define PI_HALF 1.5707963267948966
#define RECIPROCAL_PI 0.3183098861837907
#define RECIPROCAL_PI2 0.15915494309189535
#define EPSILON 1e-6
#ifndef saturate
#define saturate( a ) clamp( a, 0.0, 1.0 )
#endif
#define whiteComplement( a ) ( 1.0 - saturate( a ) )
float pow2( const in float x ) { return x*x; }
vec3 pow2( const in vec3 x ) { return x*x; }
float pow3( const in float x ) { return x*x*x; }
float pow4( const in float x ) { float x2 = x*x; return x2*x2; }
float max3( const in vec3 v ) { return max( max( v.x, v.y ), v.z ); }
float average( const in vec3 v ) { return dot( v, vec3( 0.3333333 ) ); }
highp float rand( const in vec2 uv ) {
	const highp float a = 12.9898, b = 78.233, c = 43758.5453;
	highp float dt = dot( uv.xy, vec2( a,b ) ), sn = mod( dt, PI );
	return fract( sin( sn ) * c );
}
#ifdef HIGH_PRECISION
	float precisionSafeLength( vec3 v ) { return length( v ); }
#else
	float precisionSafeLength( vec3 v ) {
		float maxComponent = max3( abs( v ) );
		return length( v / maxComponent ) * maxComponent;
	}
#endif
struct IncidentLight {
	vec3 color;
	vec3 direction;
	bool visible;
};
struct ReflectedLight {
	vec3 directDiffuse;
	vec3 directSpecular;
	vec3 indirectDiffuse;
	vec3 indirectSpecular;
};
#ifdef USE_ALPHAHASH
	varying vec3 vPosition;
#endif
vec3 transformDirection( in vec3 dir, in mat4 matrix ) {
	return normalize( ( matrix * vec4( dir, 0.0 ) ).xyz );
}
#define inverseTransformDirection transformDirectionByInverseViewMatrix
vec3 transformNormalByInverseViewMatrix( in vec3 normal, in mat4 viewMatrix ) {
	return normalize( ( vec4( normal, 0.0 ) * viewMatrix ).xyz );
}
vec3 transformDirectionByInverseViewMatrix( in vec3 dir, in mat4 viewMatrix ) {
	return normalize( ( vec4( dir, 0.0 ) * viewMatrix ).xyz );
}
bool isPerspectiveMatrix( mat4 m ) {
	return m[ 2 ][ 3 ] == - 1.0;
}
vec2 equirectUv( in vec3 dir ) {
	float u = atan( dir.z, dir.x ) * RECIPROCAL_PI2 + 0.5;
	float v = asin( clamp( dir.y, - 1.0, 1.0 ) ) * RECIPROCAL_PI + 0.5;
	return vec2( u, v );
}
vec3 BRDF_Lambert( const in vec3 diffuseColor ) {
	return RECIPROCAL_PI * diffuseColor;
}
vec3 F_Schlick( const in vec3 f0, const in float f90, const in float dotVH ) {
	float fresnel = exp2( ( - 5.55473 * dotVH - 6.98316 ) * dotVH );
	return f0 * ( 1.0 - fresnel ) + ( f90 * fresnel );
}
float F_Schlick( const in float f0, const in float f90, const in float dotVH ) {
	float fresnel = exp2( ( - 5.55473 * dotVH - 6.98316 ) * dotVH );
	return f0 * ( 1.0 - fresnel ) + ( f90 * fresnel );
} // validated`,defaultnormal_vertex:`vec3 transformedNormal = objectNormal;
#ifdef USE_TANGENT
	vec3 transformedTangent = objectTangent;
#endif
#ifdef USE_BATCHING
	mat3 bm = mat3( batchingMatrix );
	transformedNormal /= vec3( dot( bm[ 0 ], bm[ 0 ] ), dot( bm[ 1 ], bm[ 1 ] ), dot( bm[ 2 ], bm[ 2 ] ) );
	transformedNormal = bm * transformedNormal;
	#ifdef USE_TANGENT
		transformedTangent = bm * transformedTangent;
	#endif
#endif
#ifdef USE_INSTANCING
	mat3 im = mat3( instanceMatrix );
	transformedNormal /= vec3( dot( im[ 0 ], im[ 0 ] ), dot( im[ 1 ], im[ 1 ] ), dot( im[ 2 ], im[ 2 ] ) );
	transformedNormal = im * transformedNormal;
	#ifdef USE_TANGENT
		transformedTangent = im * transformedTangent;
	#endif
#endif
transformedNormal = normalMatrix * transformedNormal;
#ifdef FLIP_SIDED
	transformedNormal = - transformedNormal;
#endif
#ifdef USE_TANGENT
	transformedTangent = ( modelViewMatrix * vec4( transformedTangent, 0.0 ) ).xyz;
#endif`,displacementmap_pars_vertex:`#ifdef USE_DISPLACEMENTMAP
	uniform sampler2D displacementMap;
	uniform float displacementScale;
	uniform float displacementBias;
#endif`,displacementmap_vertex:`#ifdef USE_DISPLACEMENTMAP
	transformed += normalize( objectNormal ) * ( texture2D( displacementMap, vDisplacementMapUv ).x * displacementScale + displacementBias );
#endif`,emissivemap_fragment:`#ifdef USE_EMISSIVEMAP
	vec4 emissiveColor = texture2D( emissiveMap, vEmissiveMapUv );
	#ifdef DECODE_VIDEO_TEXTURE_EMISSIVE
		emissiveColor = sRGBTransferEOTF( emissiveColor );
	#endif
	totalEmissiveRadiance *= emissiveColor.rgb;
#endif`,emissivemap_pars_fragment:`#ifdef USE_EMISSIVEMAP
	uniform sampler2D emissiveMap;
#endif`,colorspace_fragment:`gl_FragColor = linearToOutputTexel( gl_FragColor );`,colorspace_pars_fragment:`vec4 LinearTransferOETF( in vec4 value ) {
	return value;
}
vec4 sRGBTransferEOTF( in vec4 value ) {
	return vec4( mix( pow( value.rgb * 0.9478672986 + vec3( 0.0521327014 ), vec3( 2.4 ) ), value.rgb * 0.0773993808, vec3( lessThanEqual( value.rgb, vec3( 0.04045 ) ) ) ), value.a );
}
vec4 sRGBTransferOETF( in vec4 value ) {
	return vec4( mix( pow( value.rgb, vec3( 0.41666 ) ) * 1.055 - vec3( 0.055 ), value.rgb * 12.92, vec3( lessThanEqual( value.rgb, vec3( 0.0031308 ) ) ) ), value.a );
}`,envmap_fragment:`#ifdef USE_ENVMAP
	#ifdef ENV_WORLDPOS
		vec3 cameraToFrag;
		if ( isOrthographic ) {
			cameraToFrag = normalize( vec3( - viewMatrix[ 0 ][ 2 ], - viewMatrix[ 1 ][ 2 ], - viewMatrix[ 2 ][ 2 ] ) );
		} else {
			cameraToFrag = normalize( vWorldPosition - cameraPosition );
		}
		vec3 worldNormal = transformNormalByInverseViewMatrix( normal, viewMatrix );
		#ifdef ENVMAP_MODE_REFLECTION
			vec3 reflectVec = reflect( cameraToFrag, worldNormal );
		#else
			vec3 reflectVec = refract( cameraToFrag, worldNormal, refractionRatio );
		#endif
	#else
		vec3 reflectVec = vReflect;
	#endif
	#ifdef ENVMAP_TYPE_CUBE
		vec4 envColor = textureCube( envMap, envMapRotation * reflectVec );
		#ifdef ENVMAP_BLENDING_MULTIPLY
			outgoingLight = mix( outgoingLight, outgoingLight * envColor.xyz, specularStrength * reflectivity );
		#elif defined( ENVMAP_BLENDING_MIX )
			outgoingLight = mix( outgoingLight, envColor.xyz, specularStrength * reflectivity );
		#elif defined( ENVMAP_BLENDING_ADD )
			outgoingLight += envColor.xyz * specularStrength * reflectivity;
		#endif
	#endif
#endif`,envmap_common_pars_fragment:`#ifdef USE_ENVMAP
	uniform float envMapIntensity;
	uniform mat3 envMapRotation;
	uniform samplerCube envMap;
	#ifdef ENVMAP_TYPE_PMREM
		float roughnessToMip( const in float roughness ) {
			float r = clamp( roughness, 0.0, 1.0 );
			return ENVMAP_MAX_LOD * r * ( 2.0 - r );
		}
	#endif
#endif`,envmap_pars_fragment:`#ifdef USE_ENVMAP
	uniform float reflectivity;
	#if defined( USE_BUMPMAP ) || defined( USE_NORMALMAP ) || defined( PHONG ) || defined( LAMBERT )
		#define ENV_WORLDPOS
	#endif
	#ifdef ENV_WORLDPOS
		varying vec3 vWorldPosition;
		uniform float refractionRatio;
	#else
		varying vec3 vReflect;
	#endif
#endif`,envmap_pars_vertex:`#ifdef USE_ENVMAP
	#if defined( USE_BUMPMAP ) || defined( USE_NORMALMAP ) || defined( PHONG ) || defined( LAMBERT )
		#define ENV_WORLDPOS
	#endif
	#ifdef ENV_WORLDPOS
		
		varying vec3 vWorldPosition;
	#else
		varying vec3 vReflect;
		uniform float refractionRatio;
	#endif
#endif`,envmap_physical_pars_fragment:`#ifdef USE_ANISOTROPY
	vec3 getAnisotropyBentNormal( const in vec3 viewDir, const in vec3 normal, const in float roughness, const in vec3 bitangent, const in float anisotropy ) {
		vec3 bentNormal = cross( bitangent, viewDir );
		bentNormal = normalize( cross( bentNormal, bitangent ) );
		return normalize( mix( bentNormal, normal, pow2( pow2( 1.0 - anisotropy * ( 1.0 - roughness ) ) ) ) );
	}
#endif
#ifdef USE_ENVMAP
	vec3 getIBLIrradiance( const in vec3 normal ) {
		#ifdef ENVMAP_TYPE_PMREM
			vec3 worldNormal = transformNormalByInverseViewMatrix( normal, viewMatrix );
			vec4 envMapColor = textureLod( envMap, envMapRotation * worldNormal, ENVMAP_MAX_LOD );
			return PI * envMapColor.rgb * envMapIntensity;
		#else
			return vec3( 0.0 );
		#endif
	}
	vec3 getIBLRadiance( const in vec3 viewDir, const in vec3 normal, const in float roughness ) {
		#ifdef ENVMAP_TYPE_PMREM
			vec3 reflectVec = reflect( - viewDir, normal );
			reflectVec = normalize( mix( reflectVec, normal, pow4( roughness ) ) );
			reflectVec = transformDirectionByInverseViewMatrix( reflectVec, viewMatrix );
			vec4 envMapColor = textureLod( envMap, envMapRotation * reflectVec, roughnessToMip( roughness ) );
			return envMapColor.rgb * envMapIntensity;
		#else
			return vec3( 0.0 );
		#endif
	}
	#ifdef USE_RETROREFLECTION
		vec3 getIBLRetroRadiance( const in vec3 viewDir, const in vec3 normal, const in float roughness ) {
			#ifdef ENVMAP_TYPE_PMREM
				vec3 retroVec = normalize( mix( viewDir, normal, pow4( roughness ) ) );
				retroVec = transformDirectionByInverseViewMatrix( retroVec, viewMatrix );
				vec4 envMapColor = textureLod( envMap, envMapRotation * retroVec, roughnessToMip( roughness ) );
				return envMapColor.rgb * envMapIntensity;
			#else
				return vec3( 0.0 );
			#endif
		}
	#endif
	#ifdef USE_ANISOTROPY
		vec3 getIBLAnisotropyRadiance( const in vec3 viewDir, const in vec3 normal, const in float roughness, const in vec3 bitangent, const in float anisotropy ) {
			#ifdef ENVMAP_TYPE_PMREM
				return getIBLRadiance( viewDir, getAnisotropyBentNormal( viewDir, normal, roughness, bitangent, anisotropy ), roughness );
			#else
				return vec3( 0.0 );
			#endif
		}
		#ifdef USE_RETROREFLECTION
			vec3 getIBLAnisotropyRetroRadiance( const in vec3 viewDir, const in vec3 normal, const in float roughness, const in vec3 bitangent, const in float anisotropy ) {
				#ifdef ENVMAP_TYPE_PMREM
					return getIBLRetroRadiance( viewDir, getAnisotropyBentNormal( viewDir, normal, roughness, bitangent, anisotropy ), roughness );
				#else
					return vec3( 0.0 );
				#endif
			}
		#endif
	#endif
#endif`,envmap_vertex:`#ifdef USE_ENVMAP
	#ifdef ENV_WORLDPOS
		vWorldPosition = worldPosition.xyz;
	#else
		vec3 cameraToVertex;
		if ( isOrthographic ) {
			cameraToVertex = normalize( vec3( - viewMatrix[ 0 ][ 2 ], - viewMatrix[ 1 ][ 2 ], - viewMatrix[ 2 ][ 2 ] ) );
		} else {
			cameraToVertex = normalize( worldPosition.xyz - cameraPosition );
		}
		vec3 worldNormal = transformNormalByInverseViewMatrix( transformedNormal, viewMatrix );
		#ifdef ENVMAP_MODE_REFLECTION
			vReflect = reflect( cameraToVertex, worldNormal );
		#else
			vReflect = refract( cameraToVertex, worldNormal, refractionRatio );
		#endif
	#endif
#endif`,fog_vertex:`#ifdef USE_FOG
	vFogDepth = - mvPosition.z;
#endif`,fog_pars_vertex:`#ifdef USE_FOG
	varying float vFogDepth;
#endif`,fog_fragment:`#ifdef USE_FOG
	#ifdef FOG_EXP2
		float fogFactor = 1.0 - exp( - fogDensity * fogDensity * vFogDepth * vFogDepth );
	#else
		float fogFactor = smoothstep( fogNear, fogFar, vFogDepth );
	#endif
	gl_FragColor.rgb = mix( gl_FragColor.rgb, fogColor, fogFactor );
#endif`,fog_pars_fragment:`#ifdef USE_FOG
	uniform vec3 fogColor;
	varying float vFogDepth;
	#ifdef FOG_EXP2
		uniform float fogDensity;
	#else
		uniform float fogNear;
		uniform float fogFar;
	#endif
#endif`,gradientmap_pars_fragment:`#ifdef USE_GRADIENTMAP
	uniform sampler2D gradientMap;
#endif
vec3 getGradientIrradiance( vec3 normal, vec3 lightDirection ) {
	float dotNL = dot( normal, lightDirection );
	vec2 coord = vec2( dotNL * 0.5 + 0.5, 0.0 );
	#ifdef USE_GRADIENTMAP
		return vec3( textureLod( gradientMap, coord, 0.0 ).r );
	#else
		vec2 fw = fwidth( coord ) * 0.5;
		return mix( vec3( 0.7 ), vec3( 1.0 ), smoothstep( 0.7 - fw.x, 0.7 + fw.x, coord.x ) );
	#endif
}`,lightmap_pars_fragment:`#ifdef USE_LIGHTMAP
	uniform sampler2D lightMap;
	uniform float lightMapIntensity;
#endif`,lights_lambert_fragment:`LambertMaterial material;
material.diffuseColor = diffuseColor.rgb;
material.specularStrength = specularStrength;`,lights_lambert_pars_fragment:`varying vec3 vViewPosition;
struct LambertMaterial {
	vec3 diffuseColor;
	float specularStrength;
};
void RE_Direct_Lambert( const in IncidentLight directLight, const in vec3 geometryPosition, const in vec3 geometryNormal, const in vec3 geometryViewDir, const in vec3 geometryClearcoatNormal, const in LambertMaterial material, inout ReflectedLight reflectedLight ) {
	float dotNL = saturate( dot( geometryNormal, directLight.direction ) );
	vec3 irradiance = dotNL * directLight.color;
	reflectedLight.directDiffuse += irradiance * BRDF_Lambert( material.diffuseColor );
}
void RE_IndirectDiffuse_Lambert( const in vec3 irradiance, const in vec3 geometryPosition, const in vec3 geometryNormal, const in vec3 geometryViewDir, const in vec3 geometryClearcoatNormal, const in LambertMaterial material, inout ReflectedLight reflectedLight ) {
	reflectedLight.indirectDiffuse += irradiance * BRDF_Lambert( material.diffuseColor );
}
#define RE_Direct				RE_Direct_Lambert
#define RE_IndirectDiffuse		RE_IndirectDiffuse_Lambert`,lights_pars_begin:`uniform bool receiveShadow;
uniform vec3 ambientLightColor;
vec3 getAmbientLightIrradiance( const in vec3 ambientLightColor ) {
	vec3 irradiance = ambientLightColor;
	return irradiance;
}
float getDistanceAttenuation( const in float lightDistance, const in float cutoffDistance, const in float decayExponent ) {
	float distanceFalloff = 1.0 / max( pow( lightDistance, decayExponent ), 0.01 );
	if ( cutoffDistance > 0.0 ) {
		distanceFalloff *= pow2( saturate( 1.0 - pow4( lightDistance / cutoffDistance ) ) );
	}
	return distanceFalloff;
}
float getSpotAttenuation( const in float coneCosine, const in float penumbraCosine, const in float angleCosine ) {
	return smoothstep( coneCosine, penumbraCosine, angleCosine );
}
#if NUM_SUN_LIGHTS > 0
	struct SunLight {
		vec3 direction;
		vec3 color;
	};
	uniform SunLight sunLights[ NUM_SUN_LIGHTS ];
	void getSunLightInfo( const in SunLight sunLight, out IncidentLight light ) {
		light.color = sunLight.color;
		light.direction = sunLight.direction;
		light.visible = true;
	}
#endif
#if NUM_DIR_LIGHTS > 0
	struct DirectionalLight {
		vec3 direction;
		vec3 color;
	};
	uniform DirectionalLight directionalLights[ NUM_DIR_LIGHTS ];
	void getDirectionalLightInfo( const in DirectionalLight directionalLight, out IncidentLight light ) {
		light.color = directionalLight.color;
		light.direction = directionalLight.direction;
		light.visible = true;
	}
#endif
#if NUM_POINT_LIGHTS > 0
	struct PointLight {
		vec3 position;
		vec3 color;
		float distance;
		float decay;
	};
	uniform PointLight pointLights[ NUM_POINT_LIGHTS ];
	void getPointLightInfo( const in PointLight pointLight, const in vec3 geometryPosition, out IncidentLight light ) {
		vec3 lVector = pointLight.position - geometryPosition;
		light.direction = normalize( lVector );
		float lightDistance = length( lVector );
		light.color = pointLight.color;
		light.color *= getDistanceAttenuation( lightDistance, pointLight.distance, pointLight.decay );
		light.visible = ( light.color != vec3( 0.0 ) );
	}
#endif
#if NUM_SPOT_LIGHTS > 0
	struct SpotLight {
		vec3 position;
		vec3 direction;
		vec3 color;
		float distance;
		float decay;
		float coneCos;
		float penumbraCos;
	};
	uniform SpotLight spotLights[ NUM_SPOT_LIGHTS ];
	void getSpotLightInfo( const in SpotLight spotLight, const in vec3 geometryPosition, out IncidentLight light ) {
		vec3 lVector = spotLight.position - geometryPosition;
		light.direction = normalize( lVector );
		float angleCos = dot( light.direction, spotLight.direction );
		float spotAttenuation = getSpotAttenuation( spotLight.coneCos, spotLight.penumbraCos, angleCos );
		if ( spotAttenuation > 0.0 ) {
			float lightDistance = length( lVector );
			light.color = spotLight.color * spotAttenuation;
			light.color *= getDistanceAttenuation( lightDistance, spotLight.distance, spotLight.decay );
			light.visible = ( light.color != vec3( 0.0 ) );
		} else {
			light.color = vec3( 0.0 );
			light.visible = false;
		}
	}
#endif
#if NUM_RECT_AREA_LIGHTS > 0
	struct RectAreaLight {
		vec3 color;
		vec3 position;
		vec3 halfWidth;
		vec3 halfHeight;
	};
	uniform sampler2D ltc_1;	uniform sampler2D ltc_2;
	uniform RectAreaLight rectAreaLights[ NUM_RECT_AREA_LIGHTS ];
#endif
#if NUM_HEMI_LIGHTS > 0
	struct HemisphereLight {
		vec3 direction;
		vec3 skyColor;
		vec3 groundColor;
	};
	uniform HemisphereLight hemisphereLights[ NUM_HEMI_LIGHTS ];
	vec3 getHemisphereLightIrradiance( const in HemisphereLight hemiLight, const in vec3 normal ) {
		float dotNL = dot( normal, hemiLight.direction );
		float hemiDiffuseWeight = 0.5 * dotNL + 0.5;
		vec3 irradiance = mix( hemiLight.groundColor, hemiLight.skyColor, hemiDiffuseWeight );
		return irradiance;
	}
	vec3 getHemisphereLightRadiance( const in HemisphereLight hemiLight, const in vec3 radianceVec, const in float roughness ) {
		float alpha = pow2( roughness );
		float t = 2.0 * alpha / ( 1.0 + alpha );
		float dotRL = dot( radianceVec, hemiLight.direction );
		float pixelHalfWidth = 0.5 * length( vec2( dFdx( dotRL ), dFdy( dotRL ) ) );
		float lobeWidth2 = pow2( t ) * ( 1.0 - pow2( dotRL ) );
		float upper = sqrt( pow2( dotRL + pixelHalfWidth ) + lobeWidth2 );
		float lower = sqrt( pow2( dotRL - pixelHalfWidth ) + lobeWidth2 );
		float hemiSpecularWeight = saturate( dotRL / max( upper + lower, 2e-4 ) + 0.5 );
		return mix( hemiLight.groundColor, hemiLight.skyColor, hemiSpecularWeight ) * RECIPROCAL_PI;
	}
#endif
vec3 getIndirectLightRadiance( const in vec3 lookupVec, const in vec3 lookupNormal, const in float roughness ) {
	vec3 radiance = getAmbientLightIrradiance( ambientLightColor ) * RECIPROCAL_PI;
	#if ( NUM_HEMI_LIGHTS > 0 )
		vec3 radianceVec = normalize( mix( lookupVec, lookupNormal, pow4( roughness ) ) );
		#pragma unroll_loop_start
		for ( int i = 0; i < NUM_HEMI_LIGHTS; i ++ ) {
			radiance += getHemisphereLightRadiance( hemisphereLights[ i ], radianceVec, roughness );
		}
		#pragma unroll_loop_end
	#endif
	return radiance;
}
#include <lightprobes_pars_fragment>`,lights_toon_fragment:`ToonMaterial material;
material.diffuseColor = diffuseColor.rgb;`,lights_toon_pars_fragment:`varying vec3 vViewPosition;
struct ToonMaterial {
	vec3 diffuseColor;
};
void RE_Direct_Toon( const in IncidentLight directLight, const in vec3 geometryPosition, const in vec3 geometryNormal, const in vec3 geometryViewDir, const in vec3 geometryClearcoatNormal, const in ToonMaterial material, inout ReflectedLight reflectedLight ) {
	vec3 irradiance = getGradientIrradiance( geometryNormal, directLight.direction ) * directLight.color;
	reflectedLight.directDiffuse += irradiance * BRDF_Lambert( material.diffuseColor );
}
void RE_IndirectDiffuse_Toon( const in vec3 irradiance, const in vec3 geometryPosition, const in vec3 geometryNormal, const in vec3 geometryViewDir, const in vec3 geometryClearcoatNormal, const in ToonMaterial material, inout ReflectedLight reflectedLight ) {
	reflectedLight.indirectDiffuse += irradiance * BRDF_Lambert( material.diffuseColor );
}
#define RE_Direct				RE_Direct_Toon
#define RE_IndirectDiffuse		RE_IndirectDiffuse_Toon`,lights_phong_fragment:`BlinnPhongMaterial material;
material.diffuseColor = diffuseColor.rgb;
material.specularColor = specular;
material.specularShininess = shininess;
material.specularStrength = specularStrength;`,lights_phong_pars_fragment:`varying vec3 vViewPosition;
struct BlinnPhongMaterial {
	vec3 diffuseColor;
	vec3 specularColor;
	float specularShininess;
	float specularStrength;
};
void RE_Direct_BlinnPhong( const in IncidentLight directLight, const in vec3 geometryPosition, const in vec3 geometryNormal, const in vec3 geometryViewDir, const in vec3 geometryClearcoatNormal, const in BlinnPhongMaterial material, inout ReflectedLight reflectedLight ) {
	float dotNL = saturate( dot( geometryNormal, directLight.direction ) );
	vec3 irradiance = dotNL * directLight.color;
	reflectedLight.directDiffuse += irradiance * BRDF_Lambert( material.diffuseColor );
	reflectedLight.directSpecular += irradiance * BRDF_BlinnPhong( directLight.direction, geometryViewDir, geometryNormal, material.specularColor, material.specularShininess ) * material.specularStrength;
}
void RE_IndirectDiffuse_BlinnPhong( const in vec3 irradiance, const in vec3 geometryPosition, const in vec3 geometryNormal, const in vec3 geometryViewDir, const in vec3 geometryClearcoatNormal, const in BlinnPhongMaterial material, inout ReflectedLight reflectedLight ) {
	reflectedLight.indirectDiffuse += irradiance * BRDF_Lambert( material.diffuseColor );
}
#define RE_Direct				RE_Direct_BlinnPhong
#define RE_IndirectDiffuse		RE_IndirectDiffuse_BlinnPhong`,lights_physical_fragment:`PhysicalMaterial material;
material.diffuseColor = diffuseColor.rgb;
material.diffuseContribution = diffuseColor.rgb * ( 1.0 - metalnessFactor );
material.metalness = metalnessFactor;
vec3 dxy = max( abs( dFdx( nonPerturbedNormal ) ), abs( dFdy( nonPerturbedNormal ) ) );
float geometryRoughness = max( max( dxy.x, dxy.y ), dxy.z );
material.roughness = max( roughnessFactor, 0.045 );
material.roughness += geometryRoughness;
material.roughness = min( material.roughness, 1.0 );
#ifdef USE_DIFFUSE_ROUGHNESS
	float diffuseRoughnessFactor = diffuseRoughness;
	#ifdef USE_DIFFUSE_ROUGHNESSMAP
		diffuseRoughnessFactor *= texture2D( diffuseRoughnessMap, vDiffuseRoughnessMapUv ).r;
	#endif
	material.diffuseRoughness = saturate( diffuseRoughnessFactor );
#endif
#ifdef IOR
	material.ior = ior;
	#ifdef USE_SPECULAR
		float specularIntensityFactor = specularIntensity;
		vec3 specularColorFactor = specularColor;
		#ifdef USE_SPECULAR_COLORMAP
			specularColorFactor *= texture2D( specularColorMap, vSpecularColorMapUv ).rgb;
		#endif
		#ifdef USE_SPECULAR_INTENSITYMAP
			specularIntensityFactor *= texture2D( specularIntensityMap, vSpecularIntensityMapUv ).a;
		#endif
		material.specularF90 = mix( specularIntensityFactor, 1.0, metalnessFactor );
	#else
		float specularIntensityFactor = 1.0;
		vec3 specularColorFactor = vec3( 1.0 );
		material.specularF90 = 1.0;
	#endif
	material.specularColor = min( pow2( ( material.ior - 1.0 ) / ( material.ior + 1.0 ) ) * specularColorFactor, vec3( 1.0 ) ) * specularIntensityFactor;
	material.specularColorBlended = mix( material.specularColor, diffuseColor.rgb, metalnessFactor );
#else
	material.specularColor = vec3( 0.04 );
	material.specularColorBlended = mix( material.specularColor, diffuseColor.rgb, metalnessFactor );
	material.specularF90 = 1.0;
#endif
#ifdef USE_CLEARCOAT
	material.clearcoat = clearcoat;
	material.clearcoatRoughness = clearcoatRoughness;
	material.clearcoatF0 = vec3( 0.04 );
	material.clearcoatF90 = 1.0;
	#ifdef USE_CLEARCOATMAP
		material.clearcoat *= texture2D( clearcoatMap, vClearcoatMapUv ).x;
	#endif
	#ifdef USE_CLEARCOAT_ROUGHNESSMAP
		material.clearcoatRoughness *= texture2D( clearcoatRoughnessMap, vClearcoatRoughnessMapUv ).y;
	#endif
	material.clearcoat = saturate( material.clearcoat );	material.clearcoatRoughness = max( material.clearcoatRoughness, 0.045 );
	material.clearcoatRoughness += geometryRoughness;
	material.clearcoatRoughness = min( material.clearcoatRoughness, 1.0 );
#endif
#ifdef USE_DISPERSION
	material.dispersion = dispersion;
#endif
#ifdef USE_RETROREFLECTION
	material.retroreflectivity = retroreflectivity;
#endif
#ifdef USE_IRIDESCENCE
	material.iridescence = iridescence;
	material.iridescenceIOR = iridescenceIOR;
	#ifdef USE_IRIDESCENCEMAP
		material.iridescence *= texture2D( iridescenceMap, vIridescenceMapUv ).r;
	#endif
	#ifdef USE_IRIDESCENCE_THICKNESSMAP
		material.iridescenceThickness = (iridescenceThicknessMaximum - iridescenceThicknessMinimum) * texture2D( iridescenceThicknessMap, vIridescenceThicknessMapUv ).g + iridescenceThicknessMinimum;
	#else
		material.iridescenceThickness = iridescenceThicknessMaximum;
	#endif
#endif
#ifdef USE_SHEEN
	material.sheenColor = sheenColor;
	#ifdef USE_SHEEN_COLORMAP
		material.sheenColor *= texture2D( sheenColorMap, vSheenColorMapUv ).rgb;
	#endif
	material.sheenRoughness = clamp( sheenRoughness, 0.0001, 1.0 );
	#ifdef USE_SHEEN_ROUGHNESSMAP
		material.sheenRoughness *= texture2D( sheenRoughnessMap, vSheenRoughnessMapUv ).a;
	#endif
#endif
#ifdef USE_ANISOTROPY
	#ifdef USE_ANISOTROPYMAP
		mat2 anisotropyMat = mat2( anisotropyVector.x, anisotropyVector.y, - anisotropyVector.y, anisotropyVector.x );
		vec3 anisotropyPolar = texture2D( anisotropyMap, vAnisotropyMapUv ).rgb;
		vec2 anisotropyV = anisotropyMat * normalize( 2.0 * anisotropyPolar.rg - vec2( 1.0 ) ) * anisotropyPolar.b;
	#else
		vec2 anisotropyV = anisotropyVector;
	#endif
	material.anisotropy = length( anisotropyV );
	if( material.anisotropy == 0.0 ) {
		anisotropyV = vec2( 1.0, 0.0 );
	} else {
		anisotropyV /= material.anisotropy;
		material.anisotropy = saturate( material.anisotropy );
	}
	material.alphaT = mix( pow2( material.roughness ), 1.0, pow2( material.anisotropy ) );
	material.anisotropyT = tbn[ 0 ] * anisotropyV.x + tbn[ 1 ] * anisotropyV.y;
	material.anisotropyB = tbn[ 1 ] * anisotropyV.x - tbn[ 0 ] * anisotropyV.y;
#endif`,lights_physical_pars_fragment:`uniform sampler2D dfgLUT;
struct PhysicalMaterial {
	vec3 diffuseColor;
	vec3 diffuseContribution;
	vec3 specularColor;
	vec3 specularColorBlended;
	float roughness;
	float metalness;
	float specularF90;
	float dispersion;
	vec2 dfg;
	vec3 multiScatteringCompensation;
	#ifdef USE_DIFFUSE_ROUGHNESS
		float diffuseRoughness;
	#endif
	#ifdef USE_RETROREFLECTION
		float retroreflectivity;
	#endif
	#ifdef USE_CLEARCOAT
		float clearcoat;
		float clearcoatRoughness;
		vec3 clearcoatF0;
		float clearcoatF90;
	#endif
	#ifdef USE_IRIDESCENCE
		float iridescence;
		float iridescenceIOR;
		float iridescenceThickness;
		vec3 iridescenceFresnel;
		vec3 iridescenceF0Dielectric;
		vec3 iridescenceF0Metallic;
	#endif
	#ifdef USE_SHEEN
		vec3 sheenColor;
		float sheenRoughness;
	#endif
	#ifdef IOR
		float ior;
	#endif
	#ifdef USE_TRANSMISSION
		float transmission;
		float transmissionAlpha;
		float thickness;
		float attenuationDistance;
		vec3 attenuationColor;
	#endif
	#ifdef USE_ANISOTROPY
		float anisotropy;
		float alphaT;
		vec3 anisotropyT;
		vec3 anisotropyB;
	#endif
};
vec3 clearcoatSpecularDirect = vec3( 0.0 );
vec3 clearcoatSpecularIndirect = vec3( 0.0 );
vec3 sheenSpecularDirect = vec3( 0.0 );
vec3 sheenSpecularIndirect = vec3(0.0 );
vec3 Schlick_to_F0( const in vec3 f, const in float f90, const in float dotVH ) {
    float x = clamp( 1.0 - dotVH, 0.0, 1.0 );
    float x2 = x * x;
    float x5 = clamp( x * x2 * x2, 0.0, 0.9999 );
    return ( f - vec3( f90 ) * x5 ) / ( 1.0 - x5 );
}
#ifdef USE_DIFFUSE_ROUGHNESS
	const float EON_EPSILON = 1e-7;
	float FON_DirectionalAlbedo( const in float mu, const in float roughness, const in float A ) {
		float muComp = 1.0 - mu;
		float gOverPi = muComp * ( 0.0571085289 + muComp * ( 0.491881867 + muComp * ( - 0.332181442 + muComp * 0.0714429953 ) ) );
		return A * ( 1.0 + roughness * gOverPi );
	}
	vec3 BRDF_EON( const in vec3 lightDir, const in vec3 viewDir, const in vec3 normal, const in vec3 diffuseColor, const in float roughness ) {
		vec3 rho = saturate( diffuseColor );
		if ( roughness <= EON_EPSILON ) return BRDF_Lambert( rho );
		float dotNL = saturate( dot( normal, lightDir ) );
		float dotNV = saturate( dot( normal, viewDir ) );
		float s = dot( lightDir, viewDir ) - dotNL * dotNV;
		float sOverT = ( s > 0.0 ) ? s / max( max( dotNL, dotNV ), EON_EPSILON ) : s;
		float A = 1.0 / ( 1.0 + ( 0.5 - 2.0 / ( 3.0 * PI ) ) * roughness );
		vec3 singleScatter = rho * RECIPROCAL_PI * A * ( 1.0 + roughness * sOverT );
		float averageAlbedo = A * ( 1.0 + ( 2.0 / 3.0 - 28.0 / ( 15.0 * PI ) ) * roughness );
		float albedoV = FON_DirectionalAlbedo( dotNV, roughness, A );
		float albedoL = FON_DirectionalAlbedo( dotNL, roughness, A );
		vec3 rhoMultiScatter = rho * rho * averageAlbedo / max( vec3( EON_EPSILON ), vec3( 1.0 ) - rho * ( 1.0 - averageAlbedo ) );
		vec3 multiScatter = rhoMultiScatter * RECIPROCAL_PI
			* max( EON_EPSILON, 1.0 - albedoV )
			* max( EON_EPSILON, 1.0 - albedoL )
			/ max( EON_EPSILON, 1.0 - averageAlbedo );
		return singleScatter + multiScatter;
	}
	vec3 EON_DirectionalAlbedo( const in vec3 diffuseColor, const in float roughness, const in float dotNV ) {
		vec3 rho = saturate( diffuseColor );
		if ( roughness <= EON_EPSILON ) return rho;
		float A = 1.0 / ( 1.0 + ( 0.5 - 2.0 / ( 3.0 * PI ) ) * roughness );
		float directionalAlbedo = FON_DirectionalAlbedo( dotNV, roughness, A );
		float averageAlbedo = A * ( 1.0 + ( 2.0 / 3.0 - 28.0 / ( 15.0 * PI ) ) * roughness );
		vec3 rhoMultiScatter = rho * rho * averageAlbedo / max( vec3( EON_EPSILON ), vec3( 1.0 ) - rho * ( 1.0 - averageAlbedo ) );
		return rho * directionalAlbedo + rhoMultiScatter * ( 1.0 - directionalAlbedo );
	}
#endif
float V_GGX_SmithCorrelated( const in float alpha, const in float dotNL, const in float dotNV ) {
	float a2 = pow2( alpha );
	float gv = dotNL * sqrt( a2 + ( 1.0 - a2 ) * pow2( dotNV ) );
	float gl = dotNV * sqrt( a2 + ( 1.0 - a2 ) * pow2( dotNL ) );
	return 0.5 / max( gv + gl, EPSILON );
}
float D_GGX( const in float alpha, const in float dotNH ) {
	float a2 = pow2( alpha );
	float denom = pow2( dotNH ) * ( a2 - 1.0 ) + 1.0;
	return RECIPROCAL_PI * a2 / pow2( denom );
}
#ifdef USE_ANISOTROPY
	float V_GGX_SmithCorrelated_Anisotropic( const in float alphaT, const in float alphaB, const in float dotTV, const in float dotBV, const in float dotTL, const in float dotBL, const in float dotNV, const in float dotNL ) {
		float gv = dotNL * length( vec3( alphaT * dotTV, alphaB * dotBV, dotNV ) );
		float gl = dotNV * length( vec3( alphaT * dotTL, alphaB * dotBL, dotNL ) );
		return 0.5 / max( gv + gl, EPSILON );
	}
	float D_GGX_Anisotropic( const in float alphaT, const in float alphaB, const in float dotNH, const in float dotTH, const in float dotBH ) {
		float a2 = alphaT * alphaB;
		highp vec3 v = vec3( alphaB * dotTH, alphaT * dotBH, a2 * dotNH );
		highp float v2 = dot( v, v );
		float w2 = a2 / v2;
		return RECIPROCAL_PI * a2 * pow2 ( w2 );
	}
#endif
#ifdef USE_CLEARCOAT
	vec3 BRDF_GGX_Clearcoat( const in vec3 lightDir, const in vec3 viewDir, const in vec3 normal, const in PhysicalMaterial material) {
		vec3 f0 = material.clearcoatF0;
		float f90 = material.clearcoatF90;
		float roughness = max( material.clearcoatRoughness, 0.045 );
		float alpha = pow2( roughness );
		vec3 halfDir = normalize( lightDir + viewDir );
		float dotNL = saturate( dot( normal, lightDir ) );
		float dotNV = saturate( dot( normal, viewDir ) );
		float dotNH = saturate( dot( normal, halfDir ) );
		float dotVH = saturate( dot( viewDir, halfDir ) );
		vec3 F = F_Schlick( f0, f90, dotVH );
		float V = V_GGX_SmithCorrelated( alpha, dotNL, dotNV );
		float D = D_GGX( alpha, dotNH );
		return F * ( V * D );
	}
#endif
vec3 BRDF_GGX( const in vec3 lightDir, const in vec3 viewDir, const in vec3 normal, const in PhysicalMaterial material ) {
	vec3 f0 = material.specularColorBlended;
	float f90 = material.specularF90;
	float roughness = max( material.roughness, 0.045 );
	float alpha = pow2( roughness );
	vec3 halfDir = normalize( lightDir + viewDir );
	float dotNL = saturate( dot( normal, lightDir ) );
	float dotNV = saturate( dot( normal, viewDir ) );
	float dotNH = saturate( dot( normal, halfDir ) );
	float dotVH = saturate( dot( viewDir, halfDir ) );
	vec3 F = F_Schlick( f0, f90, dotVH );
	#ifdef USE_IRIDESCENCE
		F = mix( F, material.iridescenceFresnel, material.iridescence );
	#endif
	#ifdef USE_ANISOTROPY
		float dotTL = dot( material.anisotropyT, lightDir );
		float dotTV = dot( material.anisotropyT, viewDir );
		float dotTH = dot( material.anisotropyT, halfDir );
		float dotBL = dot( material.anisotropyB, lightDir );
		float dotBV = dot( material.anisotropyB, viewDir );
		float dotBH = dot( material.anisotropyB, halfDir );
		float alphaT = max( material.alphaT, alpha );
		float V = V_GGX_SmithCorrelated_Anisotropic( alphaT, alpha, dotTV, dotBV, dotTL, dotBL, dotNV, dotNL );
		float D = D_GGX_Anisotropic( alphaT, alpha, dotNH, dotTH, dotBH );
	#else
		float V = V_GGX_SmithCorrelated( alpha, dotNL, dotNV );
		float D = D_GGX( alpha, dotNH );
	#endif
	return F * ( V * D );
}
vec2 LTC_Uv( const in vec3 N, const in vec3 V, const in float roughness ) {
	const float LUT_SIZE = 64.0;
	const float LUT_SCALE = ( LUT_SIZE - 1.0 ) / LUT_SIZE;
	const float LUT_BIAS = 0.5 / LUT_SIZE;
	float dotNV = saturate( dot( N, V ) );
	vec2 uv = vec2( roughness, sqrt( 1.0 - dotNV ) );
	uv = uv * LUT_SCALE + LUT_BIAS;
	return uv;
}
float LTC_ClippedSphereFormFactor( const in vec3 f ) {
	float l = length( f );
	return max( ( l * l + f.z ) / ( l + 1.0 ), 0.0 );
}
vec3 LTC_EdgeVectorFormFactor( const in vec3 v1, const in vec3 v2 ) {
	float x = dot( v1, v2 );
	float y = abs( x );
	float a = 0.8543985 + ( 0.4965155 + 0.0145206 * y ) * y;
	float b = 3.4175940 + ( 4.1616724 + y ) * y;
	float v = a / b;
	float theta_sintheta = ( x > 0.0 ) ? v : 0.5 * inversesqrt( max( 1.0 - x * x, 1e-7 ) ) - v;
	return cross( v1, v2 ) * theta_sintheta;
}
vec3 LTC_Evaluate( const in vec3 N, const in vec3 V, const in vec3 P, const in mat3 mInv, const in vec3 rectCoords[ 4 ] ) {
	vec3 v1 = rectCoords[ 1 ] - rectCoords[ 0 ];
	vec3 v2 = rectCoords[ 3 ] - rectCoords[ 0 ];
	vec3 lightNormal = cross( v1, v2 );
	if( dot( lightNormal, P - rectCoords[ 0 ] ) < 0.0 ) return vec3( 0.0 );
	vec3 T1, T2;
	T1 = normalize( V - N * dot( V, N ) );
	T2 = - cross( N, T1 );
	mat3 mat = mInv * transpose( mat3( T1, T2, N ) );
	vec3 coords[ 4 ];
	coords[ 0 ] = mat * ( rectCoords[ 0 ] - P );
	coords[ 1 ] = mat * ( rectCoords[ 1 ] - P );
	coords[ 2 ] = mat * ( rectCoords[ 2 ] - P );
	coords[ 3 ] = mat * ( rectCoords[ 3 ] - P );
	coords[ 0 ] = normalize( coords[ 0 ] );
	coords[ 1 ] = normalize( coords[ 1 ] );
	coords[ 2 ] = normalize( coords[ 2 ] );
	coords[ 3 ] = normalize( coords[ 3 ] );
	vec3 vectorFormFactor = vec3( 0.0 );
	vectorFormFactor += LTC_EdgeVectorFormFactor( coords[ 0 ], coords[ 1 ] );
	vectorFormFactor += LTC_EdgeVectorFormFactor( coords[ 1 ], coords[ 2 ] );
	vectorFormFactor += LTC_EdgeVectorFormFactor( coords[ 2 ], coords[ 3 ] );
	vectorFormFactor += LTC_EdgeVectorFormFactor( coords[ 3 ], coords[ 0 ] );
	float result = LTC_ClippedSphereFormFactor( vectorFormFactor );
	return vec3( result );
}
#if defined( USE_SHEEN )
float D_Charlie( float roughness, float dotNH ) {
	float alpha = pow2( roughness );
	float invAlpha = 1.0 / alpha;
	float cos2h = dotNH * dotNH;
	float sin2h = max( 1.0 - cos2h, 0.0078125 );
	return ( 2.0 + invAlpha ) * pow( sin2h, invAlpha * 0.5 ) / ( 2.0 * PI );
}
float V_Neubelt( float dotNV, float dotNL ) {
	return saturate( 1.0 / ( 4.0 * ( dotNL + dotNV - dotNL * dotNV ) ) );
}
vec3 BRDF_Sheen( const in vec3 lightDir, const in vec3 viewDir, const in vec3 normal, vec3 sheenColor, const in float sheenRoughness ) {
	vec3 halfDir = normalize( lightDir + viewDir );
	float dotNL = saturate( dot( normal, lightDir ) );
	float dotNV = saturate( dot( normal, viewDir ) );
	float dotNH = saturate( dot( normal, halfDir ) );
	float D = D_Charlie( sheenRoughness, dotNH );
	float V = V_Neubelt( dotNV, dotNL );
	return sheenColor * ( D * V );
}
#endif
float IBLSheenBRDF( const in vec3 normal, const in vec3 viewDir, const in float roughness ) {
	float dotNV = saturate( dot( normal, viewDir ) );
	float r2 = roughness * roughness;
	float rInv = 1.0 / ( roughness + 0.1 );
	float a = -1.9362 + 1.0678 * roughness + 0.4573 * r2 - 0.8469 * rInv;
	float b = -0.6014 + 0.5538 * roughness - 0.4670 * r2 - 0.1255 * rInv;
	float DG = exp( a * dotNV + b );
	return saturate( DG );
}
vec3 EnvironmentBRDF( const in vec3 normal, const in vec3 viewDir, const in vec3 specularColor, const in float specularF90, const in float roughness ) {
	float dotNV = saturate( dot( normal, viewDir ) );
	vec2 fab = textureLod( dfgLUT, vec2( roughness, dotNV ), 0.0 ).rg;
	return specularColor * fab.x + specularF90 * fab.y;
}
#ifdef USE_IRIDESCENCE
void computeMultiscatteringIridescence( const in vec2 fab, const in vec3 specularColor, const in float specularF90, const in float iridescence, const in vec3 iridescenceF0, inout vec3 singleScatter, inout vec3 multiScatter ) {
#else
void computeMultiscattering( const in vec2 fab, const in vec3 specularColor, const in float specularF90, inout vec3 singleScatter, inout vec3 multiScatter ) {
#endif
	#ifdef USE_IRIDESCENCE
		vec3 Fr = mix( specularColor, iridescenceF0, iridescence );
	#else
		vec3 Fr = specularColor;
	#endif
	vec3 FssEss = Fr * fab.x + specularF90 * fab.y;
	float Ess = fab.x + fab.y;
	float Ems = 1.0 - Ess;
	vec3 Favg = Fr + ( 1.0 - Fr ) * 0.047619;	vec3 Fms = FssEss * Favg / ( 1.0 - Ems * Favg );
	singleScatter += FssEss;
	multiScatter += Fms * Ems;
}
#if NUM_RECT_AREA_LIGHTS > 0
	void RE_Direct_RectArea_Physical( const in RectAreaLight rectAreaLight, const in vec3 geometryPosition, const in vec3 geometryNormal, const in vec3 geometryViewDir, const in vec3 geometryClearcoatNormal, const in PhysicalMaterial material, inout ReflectedLight reflectedLight ) {
		vec3 normal = geometryNormal;
		vec3 viewDir = geometryViewDir;
		vec3 position = geometryPosition;
		vec3 lightPos = rectAreaLight.position;
		vec3 halfWidth = rectAreaLight.halfWidth;
		vec3 halfHeight = rectAreaLight.halfHeight;
		vec3 lightColor = rectAreaLight.color;
		float roughness = material.roughness;
		vec3 rectCoords[ 4 ];
		rectCoords[ 0 ] = lightPos + halfWidth - halfHeight;		rectCoords[ 1 ] = lightPos - halfWidth - halfHeight;
		rectCoords[ 2 ] = lightPos - halfWidth + halfHeight;
		rectCoords[ 3 ] = lightPos + halfWidth + halfHeight;
		vec2 uv = LTC_Uv( normal, viewDir, roughness );
		vec4 t1 = textureLod( ltc_1, uv, 0.0 );
		vec4 t2 = textureLod( ltc_2, uv, 0.0 );
		mat3 mInv = mat3(
			vec3( t1.x, 0, t1.y ),
			vec3(    0, 1,    0 ),
			vec3( t1.z, 0, t1.w )
		);
		vec3 fresnel = ( material.specularColorBlended * t2.x + ( material.specularF90 - material.specularColorBlended ) * t2.y );
		reflectedLight.directSpecular += lightColor * fresnel * LTC_Evaluate( normal, viewDir, position, mInv, rectCoords );
		reflectedLight.directDiffuse += lightColor * material.diffuseContribution * LTC_Evaluate( normal, viewDir, position, mat3( 1.0 ), rectCoords );
		#ifdef USE_CLEARCOAT
			vec3 Ncc = geometryClearcoatNormal;
			vec2 uvClearcoat = LTC_Uv( Ncc, viewDir, material.clearcoatRoughness );
			vec4 t1Clearcoat = textureLod( ltc_1, uvClearcoat, 0.0 );
			vec4 t2Clearcoat = textureLod( ltc_2, uvClearcoat, 0.0 );
			mat3 mInvClearcoat = mat3(
				vec3( t1Clearcoat.x, 0, t1Clearcoat.y ),
				vec3(             0, 1,             0 ),
				vec3( t1Clearcoat.z, 0, t1Clearcoat.w )
			);
			vec3 fresnelClearcoat = material.clearcoatF0 * t2Clearcoat.x + ( material.clearcoatF90 - material.clearcoatF0 ) * t2Clearcoat.y;
			clearcoatSpecularDirect += lightColor * fresnelClearcoat * LTC_Evaluate( Ncc, viewDir, position, mInvClearcoat, rectCoords );
		#endif
	}
#endif
void RE_Direct_Physical( const in IncidentLight directLight, const in vec3 geometryPosition, const in vec3 geometryNormal, const in vec3 geometryViewDir, const in vec3 geometryClearcoatNormal, const in PhysicalMaterial material, inout ReflectedLight reflectedLight ) {
	float dotNL = saturate( dot( geometryNormal, directLight.direction ) );
	vec3 irradiance = dotNL * directLight.color;
	#ifdef USE_CLEARCOAT
		float dotNLcc = saturate( dot( geometryClearcoatNormal, directLight.direction ) );
		vec3 ccIrradiance = dotNLcc * directLight.color;
		clearcoatSpecularDirect += ccIrradiance * BRDF_GGX_Clearcoat( directLight.direction, geometryViewDir, geometryClearcoatNormal, material );
	#endif
	#ifdef USE_SHEEN
 
 		sheenSpecularDirect += irradiance * BRDF_Sheen( directLight.direction, geometryViewDir, geometryNormal, material.sheenColor, material.sheenRoughness );
 
 		float sheenAlbedoV = IBLSheenBRDF( geometryNormal, geometryViewDir, material.sheenRoughness );
 		float sheenAlbedoL = IBLSheenBRDF( geometryNormal, directLight.direction, material.sheenRoughness );
 
 		float sheenEnergyComp = 1.0 - max3( material.sheenColor ) * max( sheenAlbedoV, sheenAlbedoL );
 
 		irradiance *= sheenEnergyComp;
 
 	#endif
	vec3 specularBRDF = BRDF_GGX( directLight.direction, geometryViewDir, geometryNormal, material );
	#ifdef USE_RETROREFLECTION
		vec3 retroViewDir = reflect( - geometryViewDir, geometryNormal );
		vec3 retroSpecularBRDF = BRDF_GGX( directLight.direction, retroViewDir, geometryNormal, material );
		specularBRDF = mix( specularBRDF, retroSpecularBRDF, saturate( material.retroreflectivity ) );
	#endif
	reflectedLight.directSpecular += irradiance * specularBRDF * material.multiScatteringCompensation;
	vec3 halfDir = normalize( directLight.direction + geometryViewDir );
	float dotVH = saturate( dot( geometryViewDir, halfDir ) );
	vec3 F = F_Schlick( material.specularColor, material.specularF90, dotVH );
	#ifdef USE_RETROREFLECTION
		vec3 retroHalfDir = normalize( directLight.direction + retroViewDir );
		float dotRetroVH = saturate( dot( retroViewDir, retroHalfDir ) );
		vec3 retroF = F_Schlick( material.specularColor, material.specularF90, dotRetroVH );
		F = mix( F, retroF, saturate( material.retroreflectivity ) );
	#endif
	#ifdef USE_DIFFUSE_ROUGHNESS
		vec3 diffuseBRDF = BRDF_EON( directLight.direction, geometryViewDir, geometryNormal, material.diffuseColor, material.diffuseRoughness ) * ( 1.0 - material.metalness );
	#else
		vec3 diffuseBRDF = BRDF_Lambert( material.diffuseContribution );
	#endif
	reflectedLight.directDiffuse += irradiance * diffuseBRDF * ( 1.0 - F );
}
void RE_IndirectDiffuse_Physical( const in vec3 irradiance, const in vec3 geometryPosition, const in vec3 geometryNormal, const in vec3 geometryViewDir, const in vec3 geometryClearcoatNormal, const in PhysicalMaterial material, inout ReflectedLight reflectedLight ) {
	vec3 singleScattering = vec3( 0.0 );
	vec3 multiScattering = vec3( 0.0 );
	#ifdef USE_IRIDESCENCE
		computeMultiscatteringIridescence( material.dfg, material.specularColor, material.specularF90, material.iridescence, material.iridescenceF0Dielectric, singleScattering, multiScattering );
	#else
		computeMultiscattering( material.dfg, material.specularColor, material.specularF90, singleScattering, multiScattering );
	#endif
	#ifdef USE_DIFFUSE_ROUGHNESS
		float dotNV = saturate( dot( geometryNormal, geometryViewDir ) );
		vec3 diffuseAlbedo = EON_DirectionalAlbedo( material.diffuseColor, material.diffuseRoughness, dotNV ) * ( 1.0 - material.metalness );
		vec3 diffuse = irradiance * RECIPROCAL_PI * diffuseAlbedo * ( 1.0 - singleScattering - multiScattering );
	#else
		vec3 diffuse = irradiance * BRDF_Lambert( material.diffuseContribution ) * ( 1.0 - singleScattering - multiScattering );
	#endif
	#ifdef USE_SHEEN
		float sheenAlbedo = IBLSheenBRDF( geometryNormal, geometryViewDir, material.sheenRoughness );
		sheenSpecularIndirect += irradiance * material.sheenColor * sheenAlbedo * RECIPROCAL_PI;
		float sheenEnergyComp = 1.0 - max3( material.sheenColor ) * sheenAlbedo;
		diffuse *= sheenEnergyComp;
	#endif
	reflectedLight.indirectDiffuse += diffuse;
}
void RE_IndirectSpecular_Physical( const in vec3 radiance, const in vec3 clearcoatRadiance, const in vec3 geometryPosition, const in vec3 geometryNormal, const in vec3 geometryViewDir, const in vec3 geometryClearcoatNormal, const in PhysicalMaterial material, inout ReflectedLight reflectedLight) {
	#ifdef USE_CLEARCOAT
		clearcoatSpecularIndirect += clearcoatRadiance * EnvironmentBRDF( geometryClearcoatNormal, geometryViewDir, material.clearcoatF0, material.clearcoatF90, material.clearcoatRoughness );
	#endif
	vec3 singleScatteringDielectric = vec3( 0.0 );
	vec3 multiScatteringDielectric = vec3( 0.0 );
	vec3 singleScatteringMetallic = vec3( 0.0 );
	vec3 multiScatteringMetallic = vec3( 0.0 );
	#ifdef USE_IRIDESCENCE
		computeMultiscatteringIridescence( material.dfg, material.specularColor, material.specularF90, material.iridescence, material.iridescenceF0Dielectric, singleScatteringDielectric, multiScatteringDielectric );
		computeMultiscatteringIridescence( material.dfg, material.diffuseColor, material.specularF90, material.iridescence, material.iridescenceF0Metallic, singleScatteringMetallic, multiScatteringMetallic );
	#else
		computeMultiscattering( material.dfg, material.specularColor, material.specularF90, singleScatteringDielectric, multiScatteringDielectric );
		computeMultiscattering( material.dfg, material.diffuseColor, material.specularF90, singleScatteringMetallic, multiScatteringMetallic );
	#endif
	vec3 singleScattering = mix( singleScatteringDielectric, singleScatteringMetallic, material.metalness );
	vec3 multiScattering = mix( multiScatteringDielectric, multiScatteringMetallic, material.metalness );
	vec3 indirectSpecular = radiance * ( singleScattering + multiScattering );
	#ifdef USE_SHEEN
		float sheenAlbedo = IBLSheenBRDF( geometryNormal, geometryViewDir, material.sheenRoughness );
		float sheenEnergyComp = 1.0 - max3( material.sheenColor ) * sheenAlbedo;
		indirectSpecular *= sheenEnergyComp;
	#endif
	reflectedLight.indirectSpecular += indirectSpecular;
}
#define RE_Direct				RE_Direct_Physical
#define RE_Direct_RectArea		RE_Direct_RectArea_Physical
#define RE_IndirectDiffuse		RE_IndirectDiffuse_Physical
#define RE_IndirectSpecular		RE_IndirectSpecular_Physical
float computeSpecularOcclusion( const in float dotNV, const in float ambientOcclusion, const in float roughness ) {
	return saturate( pow( dotNV + ambientOcclusion, exp2( - 16.0 * roughness - 1.0 ) ) - 1.0 + ambientOcclusion );
}
vec3 computeMultiBounceOcclusion( const in float visibility, const in vec3 albedo ) {
	vec3 a = 2.0404 * albedo - 0.3324;
	vec3 b = - 4.7951 * albedo + 0.6417;
	vec3 c = 2.7552 * albedo + 0.6903;
	return max( vec3( visibility ), ( ( visibility * a + b ) * visibility + c ) * visibility );
}`,lights_fragment_begin:`
vec3 geometryPosition = - vViewPosition;
vec3 geometryNormal = normal;
vec3 geometryViewDir = ( isOrthographic ) ? vec3( 0, 0, 1 ) : normalize( vViewPosition );
vec3 geometryClearcoatNormal = vec3( 0.0 );
#ifdef USE_CLEARCOAT
	geometryClearcoatNormal = clearcoatNormal;
#endif
#ifdef USE_IRIDESCENCE
	float dotNVi = saturate( dot( normal, geometryViewDir ) );
	if ( material.iridescenceThickness == 0.0 ) {
		material.iridescence = 0.0;
	} else {
		material.iridescence = saturate( material.iridescence );
	}
	if ( material.iridescence > 0.0 ) {
		vec3 iridescenceFresnelDielectric = evalIridescence( 1.0, material.iridescenceIOR, dotNVi, material.iridescenceThickness, material.specularColor );
		vec3 iridescenceFresnelMetallic = evalIridescence( 1.0, material.iridescenceIOR, dotNVi, material.iridescenceThickness, material.diffuseColor );
		material.iridescenceFresnel = mix( iridescenceFresnelDielectric, iridescenceFresnelMetallic, material.metalness );
		material.iridescenceF0Dielectric = Schlick_to_F0( iridescenceFresnelDielectric, 1.0, dotNVi );
		material.iridescenceF0Metallic = Schlick_to_F0( iridescenceFresnelMetallic, 1.0, dotNVi );
	}
#endif
#ifdef STANDARD
	float dotNVms = saturate( dot( geometryNormal, geometryViewDir ) );
	material.dfg = textureLod( dfgLUT, vec2( material.roughness, dotNVms ), 0.0 ).rg;
	#if ( NUM_SUN_LIGHTS > 0 || NUM_DIR_LIGHTS > 0 || NUM_POINT_LIGHTS > 0 || NUM_SPOT_LIGHTS > 0 )
		float EssMs = material.dfg.x + material.dfg.y;
		material.multiScatteringCompensation = 1.0 + material.specularColorBlended * ( 1.0 / EssMs - 1.0 );
	#endif
#endif
IncidentLight directLight;
#if ( NUM_POINT_LIGHTS > 0 ) && defined( RE_Direct )
	PointLight pointLight;
	#if defined( USE_SHADOWMAP ) && NUM_POINT_LIGHT_SHADOWS > 0
	PointLightShadow pointLightShadow;
	#endif
	#pragma unroll_loop_start
	for ( int i = 0; i < NUM_POINT_LIGHTS; i ++ ) {
		pointLight = pointLights[ i ];
		getPointLightInfo( pointLight, geometryPosition, directLight );
		#if defined( USE_SHADOWMAP ) && ( UNROLLED_LOOP_INDEX < NUM_POINT_LIGHT_SHADOWS ) && ( defined( SHADOWMAP_TYPE_PCF ) || defined( SHADOWMAP_TYPE_BASIC ) )
		pointLightShadow = pointLightShadows[ i ];
		directLight.color *= ( directLight.visible && receiveShadow ) ? getPointShadow( pointShadowMap[ i ], pointLightShadow.shadowMapSize, pointLightShadow.shadowIntensity, pointLightShadow.shadowBias, pointLightShadow.shadowRadius, vPointShadowCoord[ i ], pointLightShadow.shadowCameraNear, pointLightShadow.shadowCameraFar ) : 1.0;
		#endif
		RE_Direct( directLight, geometryPosition, geometryNormal, geometryViewDir, geometryClearcoatNormal, material, reflectedLight );
	}
	#pragma unroll_loop_end
#endif
#if ( NUM_SPOT_LIGHTS > 0 ) && defined( RE_Direct )
	SpotLight spotLight;
	vec4 spotColor;
	vec3 spotLightCoord;
	bool inSpotLightMap;
	#if defined( USE_SHADOWMAP ) && NUM_SPOT_LIGHT_SHADOWS > 0
	SpotLightShadow spotLightShadow;
	#endif
	#pragma unroll_loop_start
	for ( int i = 0; i < NUM_SPOT_LIGHTS; i ++ ) {
		spotLight = spotLights[ i ];
		getSpotLightInfo( spotLight, geometryPosition, directLight );
		#if ( UNROLLED_LOOP_INDEX < NUM_SPOT_LIGHT_SHADOWS_WITH_MAPS )
		#define SPOT_LIGHT_MAP_INDEX UNROLLED_LOOP_INDEX
		#elif ( UNROLLED_LOOP_INDEX < NUM_SPOT_LIGHT_SHADOWS )
		#define SPOT_LIGHT_MAP_INDEX NUM_SPOT_LIGHT_MAPS
		#else
		#define SPOT_LIGHT_MAP_INDEX ( UNROLLED_LOOP_INDEX - NUM_SPOT_LIGHT_SHADOWS + NUM_SPOT_LIGHT_SHADOWS_WITH_MAPS )
		#endif
		#if ( SPOT_LIGHT_MAP_INDEX < NUM_SPOT_LIGHT_MAPS )
			spotLightCoord = vSpotLightCoord[ i ].xyz / vSpotLightCoord[ i ].w;
			inSpotLightMap = all( lessThan( abs( spotLightCoord * 2. - 1. ), vec3( 1.0 ) ) );
			spotColor = texture2D( spotLightMap[ SPOT_LIGHT_MAP_INDEX ], spotLightCoord.xy );
			directLight.color = inSpotLightMap ? directLight.color * spotColor.rgb : directLight.color;
		#endif
		#undef SPOT_LIGHT_MAP_INDEX
		#if defined( USE_SHADOWMAP ) && ( UNROLLED_LOOP_INDEX < NUM_SPOT_LIGHT_SHADOWS )
		spotLightShadow = spotLightShadows[ i ];
		directLight.color *= ( directLight.visible && receiveShadow ) ? getShadow( spotShadowMap[ i ], spotLightShadow.shadowMapSize, spotLightShadow.shadowIntensity, spotLightShadow.shadowBias, spotLightShadow.shadowRadius, vSpotLightCoord[ i ] ) : 1.0;
		#endif
		RE_Direct( directLight, geometryPosition, geometryNormal, geometryViewDir, geometryClearcoatNormal, material, reflectedLight );
	}
	#pragma unroll_loop_end
#endif
#if ( NUM_SUN_LIGHTS > 0 ) && defined( RE_Direct )
	SunLight sunLight;
	#if defined( USE_SHADOWMAP ) && NUM_SUN_LIGHT_SHADOWS > 0
	SunLightShadow sunLightShadow;
	#endif
	#pragma unroll_loop_start
	for ( int i = 0; i < NUM_SUN_LIGHTS; i ++ ) {
		sunLight = sunLights[ i ];
		getSunLightInfo( sunLight, directLight );
		#if defined( USE_SHADOWMAP ) && ( UNROLLED_LOOP_INDEX < NUM_SUN_LIGHT_SHADOWS )
		sunLightShadow = sunLightShadows[ i ];
		directLight.color *= ( directLight.visible && receiveShadow ) ? getSunShadow( sunShadowMap[ i ], sunLightShadow, UNROLLED_LOOP_INDEX ) : 1.0;
		#endif
		RE_Direct( directLight, geometryPosition, geometryNormal, geometryViewDir, geometryClearcoatNormal, material, reflectedLight );
	}
	#pragma unroll_loop_end
#endif
#if ( NUM_DIR_LIGHTS > 0 ) && defined( RE_Direct )
	DirectionalLight directionalLight;
	#if defined( USE_SHADOWMAP ) && NUM_DIR_LIGHT_SHADOWS > 0
	DirectionalLightShadow directionalLightShadow;
	#endif
	#pragma unroll_loop_start
	for ( int i = 0; i < NUM_DIR_LIGHTS; i ++ ) {
		directionalLight = directionalLights[ i ];
		getDirectionalLightInfo( directionalLight, directLight );
		#if defined( USE_SHADOWMAP ) && ( UNROLLED_LOOP_INDEX < NUM_DIR_LIGHT_SHADOWS )
		directionalLightShadow = directionalLightShadows[ i ];
		directLight.color *= ( directLight.visible && receiveShadow ) ? getShadow( directionalShadowMap[ i ], directionalLightShadow.shadowMapSize, directionalLightShadow.shadowIntensity, directionalLightShadow.shadowBias, directionalLightShadow.shadowRadius, vDirectionalShadowCoord[ i ] ) : 1.0;
		#endif
		RE_Direct( directLight, geometryPosition, geometryNormal, geometryViewDir, geometryClearcoatNormal, material, reflectedLight );
	}
	#pragma unroll_loop_end
#endif
#if ( NUM_RECT_AREA_LIGHTS > 0 ) && defined( RE_Direct_RectArea )
	RectAreaLight rectAreaLight;
	#pragma unroll_loop_start
	for ( int i = 0; i < NUM_RECT_AREA_LIGHTS; i ++ ) {
		rectAreaLight = rectAreaLights[ i ];
		RE_Direct_RectArea( rectAreaLight, geometryPosition, geometryNormal, geometryViewDir, geometryClearcoatNormal, material, reflectedLight );
	}
	#pragma unroll_loop_end
#endif
#if defined( RE_IndirectDiffuse )
	vec3 irradiance = getAmbientLightIrradiance( ambientLightColor );
	#if ( NUM_HEMI_LIGHTS > 0 )
		#pragma unroll_loop_start
		for ( int i = 0; i < NUM_HEMI_LIGHTS; i ++ ) {
			irradiance += getHemisphereLightIrradiance( hemisphereLights[ i ], geometryNormal );
		}
		#pragma unroll_loop_end
	#endif
	#if NUM_LIGHT_PROBE_GRIDS > 0
		vec3 probeWorldPos = ( ( vec4( geometryPosition, 1.0 ) - viewMatrix[ 3 ] ) * viewMatrix ).xyz;
		vec3 probeWorldNormal = transformNormalByInverseViewMatrix( geometryNormal, viewMatrix );
		int probeGrid = - 1;
		#pragma unroll_loop_start
		for ( int i = 0; i < NUM_LIGHT_PROBE_GRIDS; i ++ ) {
			if ( isInsideLightProbeGrid( probeWorldPos, probeWorldNormal, probesMin[ i ], probesMax[ i ], probesResolution[ i ] ) ) probeGrid = UNROLLED_LOOP_INDEX;
		}
		#pragma unroll_loop_end
		#pragma unroll_loop_start
		for ( int i = 0; i < NUM_LIGHT_PROBE_GRIDS; i ++ ) {
			if ( probeGrid == UNROLLED_LOOP_INDEX ) irradiance += getLightProbeGridIrradiance( probesSH[ i ], probesMin[ i ], probesMax[ i ], probesResolution[ i ], probeWorldPos, probeWorldNormal ) * probesIntensity[ i ];
		}
		#pragma unroll_loop_end
	#endif
#endif
#if defined( RE_IndirectSpecular )
	#ifdef USE_ANISOTROPY
		vec3 radianceNormal = getAnisotropyBentNormal( geometryViewDir, geometryNormal, material.roughness, material.anisotropyB, material.anisotropy );
	#else
		vec3 radianceNormal = geometryNormal;
	#endif
	vec3 radiance = getIndirectLightRadiance( reflect( - geometryViewDir, radianceNormal ), radianceNormal, material.roughness );
	#ifdef USE_RETROREFLECTION
		radiance = mix( radiance, getIndirectLightRadiance( geometryViewDir, radianceNormal, material.roughness ), saturate( material.retroreflectivity ) );
	#endif
	vec3 clearcoatRadiance = vec3( 0.0 );
	#ifdef USE_CLEARCOAT
		clearcoatRadiance += getIndirectLightRadiance( reflect( - geometryViewDir, geometryClearcoatNormal ), geometryClearcoatNormal, material.clearcoatRoughness );
	#endif
#endif`,lights_fragment_maps:`#if defined( RE_IndirectDiffuse )
	#ifdef USE_LIGHTMAP
		vec4 lightMapTexel = texture2D( lightMap, vLightMapUv );
		vec3 lightMapIrradiance = lightMapTexel.rgb * lightMapIntensity;
		irradiance += lightMapIrradiance;
	#endif
	#if defined( USE_ENVMAP ) && defined( ENVMAP_TYPE_PMREM )
		#if defined( STANDARD ) || defined( LAMBERT ) || defined( PHONG )
			irradiance += getIBLIrradiance( geometryNormal );
		#endif
	#endif
#endif
#if defined( USE_ENVMAP ) && defined( RE_IndirectSpecular )
	#ifdef USE_ANISOTROPY
		vec3 iblRadiance = getIBLAnisotropyRadiance( geometryViewDir, geometryNormal, material.roughness, material.anisotropyB, material.anisotropy );
	#else
		vec3 iblRadiance = getIBLRadiance( geometryViewDir, geometryNormal, material.roughness );
	#endif
	#ifdef USE_RETROREFLECTION
		#ifdef USE_ANISOTROPY
			vec3 retroIBLRadiance = getIBLAnisotropyRetroRadiance( geometryViewDir, geometryNormal, material.roughness, material.anisotropyB, material.anisotropy );
		#else
			vec3 retroIBLRadiance = getIBLRetroRadiance( geometryViewDir, geometryNormal, material.roughness );
		#endif
		iblRadiance = mix( iblRadiance, retroIBLRadiance, saturate( material.retroreflectivity ) );
	#endif
	radiance += iblRadiance;
	#ifdef USE_CLEARCOAT
		clearcoatRadiance += getIBLRadiance( geometryViewDir, geometryClearcoatNormal, material.clearcoatRoughness );
	#endif
#endif`,lights_fragment_end:`#if defined( RE_IndirectDiffuse )
	RE_IndirectDiffuse( irradiance, geometryPosition, geometryNormal, geometryViewDir, geometryClearcoatNormal, material, reflectedLight );
#endif
#if defined( RE_IndirectSpecular )
	RE_IndirectSpecular( radiance, clearcoatRadiance, geometryPosition, geometryNormal, geometryViewDir, geometryClearcoatNormal, material, reflectedLight );
#endif`,lightprobes_pars_fragment:`#if NUM_LIGHT_PROBE_GRIDS > 0
uniform highp sampler3D probesSH[ NUM_LIGHT_PROBE_GRIDS ];
uniform vec3 probesMin[ NUM_LIGHT_PROBE_GRIDS ];
uniform vec3 probesMax[ NUM_LIGHT_PROBE_GRIDS ];
uniform vec3 probesResolution[ NUM_LIGHT_PROBE_GRIDS ];
uniform float probesIntensity[ NUM_LIGHT_PROBE_GRIDS ];
bool isInsideLightProbeGrid( vec3 worldPos, vec3 worldNormal, vec3 probesMin, vec3 probesMax, vec3 probesResolution ) {
	vec3 spacing = ( probesMax - probesMin ) / probesResolution;
	vec3 samplePos = worldPos + worldNormal * spacing * 0.5 * step( 1.5, probesResolution );
	vec3 margin = spacing * 0.01;
	return all( greaterThanEqual( samplePos, probesMin - margin ) ) && all( lessThanEqual( samplePos, probesMax + margin ) );
}
vec3 getLightProbeGridIrradiance( highp sampler3D probesSH, vec3 probesMin, vec3 probesMax, vec3 probesResolution, vec3 worldPos, vec3 worldNormal ) {
	vec3 res = probesResolution;
	vec3 gridRange = probesMax - probesMin;
	vec3 probeSpacing = gridRange / res;
	vec3 samplePos = worldPos + worldNormal * probeSpacing * 0.5;
	vec3 uvw = clamp( ( samplePos - probesMin ) / gridRange, 0.5 / res, 1.0 - 0.5 / res );
	float nz          = res.z;
	float paddedSlices = nz + 2.0;
	float atlasDepth  = 7.0 * paddedSlices;
	float uvZBase     = uvw.z * nz + 1.0;
	vec4 s0 = textureLod( probesSH, vec3( uvw.xy, ( uvZBase                       ) / atlasDepth ), 0.0 );
	vec4 s1 = textureLod( probesSH, vec3( uvw.xy, ( uvZBase +       paddedSlices   ) / atlasDepth ), 0.0 );
	vec4 s2 = textureLod( probesSH, vec3( uvw.xy, ( uvZBase + 2.0 * paddedSlices   ) / atlasDepth ), 0.0 );
	vec4 s3 = textureLod( probesSH, vec3( uvw.xy, ( uvZBase + 3.0 * paddedSlices   ) / atlasDepth ), 0.0 );
	vec4 s4 = textureLod( probesSH, vec3( uvw.xy, ( uvZBase + 4.0 * paddedSlices   ) / atlasDepth ), 0.0 );
	vec4 s5 = textureLod( probesSH, vec3( uvw.xy, ( uvZBase + 5.0 * paddedSlices   ) / atlasDepth ), 0.0 );
	vec4 s6 = textureLod( probesSH, vec3( uvw.xy, ( uvZBase + 6.0 * paddedSlices   ) / atlasDepth ), 0.0 );
	vec3 c0 = s0.xyz;
	vec3 c1 = vec3( s0.w, s1.xy );
	vec3 c2 = vec3( s1.zw, s2.x );
	vec3 c3 = s2.yzw;
	vec3 c4 = s3.xyz;
	vec3 c5 = vec3( s3.w, s4.xy );
	vec3 c6 = vec3( s4.zw, s5.x );
	vec3 c7 = s5.yzw;
	vec3 c8 = s6.xyz;
	float x = worldNormal.x, y = worldNormal.y, z = worldNormal.z;
	vec3 result = c0 * 0.886227;
	result += c1 * 2.0 * 0.511664 * y;
	result += c2 * 2.0 * 0.511664 * z;
	result += c3 * 2.0 * 0.511664 * x;
	result += c4 * 2.0 * 0.429043 * x * y;
	result += c5 * 2.0 * 0.429043 * y * z;
	result += c6 * ( 0.743125 * z * z - 0.247708 );
	result += c7 * 2.0 * 0.429043 * x * z;
	result += c8 * 0.429043 * ( x * x - y * y );
	return max( result, vec3( 0.0 ) );
}
#endif`,logdepthbuf_fragment:`#if defined( USE_LOGARITHMIC_DEPTH_BUFFER )
	gl_FragDepth = vIsPerspective == 0.0 ? gl_FragCoord.z : log2( vFragDepth ) * logDepthBufFC * 0.5;
#endif`,logdepthbuf_pars_fragment:`#if defined( USE_LOGARITHMIC_DEPTH_BUFFER )
	uniform float logDepthBufFC;
	varying float vFragDepth;
	varying float vIsPerspective;
#endif`,logdepthbuf_pars_vertex:`#ifdef USE_LOGARITHMIC_DEPTH_BUFFER
	varying float vFragDepth;
	varying float vIsPerspective;
#endif`,logdepthbuf_vertex:`#ifdef USE_LOGARITHMIC_DEPTH_BUFFER
	vFragDepth = 1.0 + gl_Position.w;
	vIsPerspective = float( isPerspectiveMatrix( projectionMatrix ) );
#endif`,map_fragment:`#ifdef USE_MAP
	vec4 sampledDiffuseColor = texture2D( map, vMapUv );
	#ifdef DECODE_VIDEO_TEXTURE
		sampledDiffuseColor = sRGBTransferEOTF( sampledDiffuseColor );
	#endif
	diffuseColor *= sampledDiffuseColor;
#endif`,map_pars_fragment:`#ifdef USE_MAP
	uniform sampler2D map;
#endif`,map_particle_fragment:`#if defined( USE_MAP ) || defined( USE_ALPHAMAP )
	#if defined( USE_POINTS_UV )
		vec2 uv = vUv;
	#else
		vec2 uv = ( uvTransform * vec3( gl_PointCoord.x, 1.0 - gl_PointCoord.y, 1 ) ).xy;
	#endif
#endif
#ifdef USE_MAP
	diffuseColor *= texture2D( map, uv );
#endif
#ifdef USE_ALPHAMAP
	diffuseColor.a *= texture2D( alphaMap, uv ).g;
#endif`,map_particle_pars_fragment:`#if defined( USE_POINTS_UV )
	varying vec2 vUv;
#else
	#if defined( USE_MAP ) || defined( USE_ALPHAMAP )
		uniform mat3 uvTransform;
	#endif
#endif
#ifdef USE_MAP
	uniform sampler2D map;
#endif
#ifdef USE_ALPHAMAP
	uniform sampler2D alphaMap;
#endif`,metalnessmap_fragment:`float metalnessFactor = metalness;
#ifdef USE_METALNESSMAP
	vec4 texelMetalness = texture2D( metalnessMap, vMetalnessMapUv );
	metalnessFactor *= texelMetalness.b;
#endif`,metalnessmap_pars_fragment:`#ifdef USE_METALNESSMAP
	uniform sampler2D metalnessMap;
#endif`,morphinstance_vertex:`#ifdef USE_INSTANCING_MORPH
	float morphTargetInfluences[ MORPHTARGETS_COUNT ];
	float morphTargetBaseInfluence = texelFetch( morphTexture, ivec2( 0, gl_InstanceID ), 0 ).r;
	for ( int i = 0; i < MORPHTARGETS_COUNT; i ++ ) {
		morphTargetInfluences[i] =  texelFetch( morphTexture, ivec2( i + 1, gl_InstanceID ), 0 ).r;
	}
#endif`,morphcolor_vertex:`#if defined( USE_MORPHCOLORS )
	#if defined( USE_COLOR_ALPHA )
		vColor *= morphTargetBaseInfluence;
	#elif defined( USE_COLOR )
		vColor.rgb *= morphTargetBaseInfluence;
	#endif
	for ( int i = 0; i < MORPHTARGETS_COUNT; i ++ ) {
		#if defined( USE_COLOR_ALPHA )
			if ( morphTargetInfluences[ i ] != 0.0 ) vColor += getMorph( gl_VertexID, i, 2 ) * morphTargetInfluences[ i ];
		#elif defined( USE_COLOR )
			if ( morphTargetInfluences[ i ] != 0.0 ) vColor.rgb += getMorph( gl_VertexID, i, 2 ).rgb * morphTargetInfluences[ i ];
		#endif
	}
#endif`,morphnormal_vertex:`#ifdef USE_MORPHNORMALS
	objectNormal *= morphTargetBaseInfluence;
	for ( int i = 0; i < MORPHTARGETS_COUNT; i ++ ) {
		if ( morphTargetInfluences[ i ] != 0.0 ) objectNormal += getMorph( gl_VertexID, i, 1 ).xyz * morphTargetInfluences[ i ];
	}
#endif`,morphtarget_pars_vertex:`#ifdef USE_MORPHTARGETS
	#ifndef USE_INSTANCING_MORPH
		uniform float morphTargetBaseInfluence;
		uniform float morphTargetInfluences[ MORPHTARGETS_COUNT ];
	#endif
	uniform sampler2DArray morphTargetsTexture;
	uniform ivec2 morphTargetsTextureSize;
	vec4 getMorph( const in int vertexIndex, const in int morphTargetIndex, const in int offset ) {
		int texelIndex = vertexIndex * MORPHTARGETS_TEXTURE_STRIDE + offset;
		int y = texelIndex / morphTargetsTextureSize.x;
		int x = texelIndex - y * morphTargetsTextureSize.x;
		ivec3 morphUV = ivec3( x, y, morphTargetIndex );
		return texelFetch( morphTargetsTexture, morphUV, 0 );
	}
#endif`,morphtarget_vertex:`#ifdef USE_MORPHTARGETS
	transformed *= morphTargetBaseInfluence;
	for ( int i = 0; i < MORPHTARGETS_COUNT; i ++ ) {
		if ( morphTargetInfluences[ i ] != 0.0 ) transformed += getMorph( gl_VertexID, i, 0 ).xyz * morphTargetInfluences[ i ];
	}
#endif`,normal_fragment_begin:`float faceDirection = gl_FrontFacing ? 1.0 : - 1.0;
#ifdef FLAT_SHADED
	vec3 fdx = dFdx( vViewPosition );
	vec3 fdy = dFdy( vViewPosition );
	vec3 normal = normalize( cross( fdx, fdy ) );
#else
	vec3 normal = normalize( vNormal );
	#ifdef DOUBLE_SIDED
		normal *= faceDirection;
	#endif
#endif
#if defined( USE_NORMALMAP_TANGENTSPACE ) || defined( USE_CLEARCOAT_NORMALMAP ) || defined( USE_ANISOTROPY )
	#ifdef USE_TANGENT
		mat3 tbn = mat3( normalize( vTangent ), normalize( vBitangent ), normal );
	#else
		mat3 tbn = getTangentFrame( - vViewPosition, normal,
		#if defined( USE_NORMALMAP )
			vNormalMapUv
		#elif defined( USE_CLEARCOAT_NORMALMAP )
			vClearcoatNormalMapUv
		#else
			vUv
		#endif
		);
	#endif
	#ifdef DOUBLE_SIDED
		tbn[0] *= faceDirection;
		tbn[1] *= faceDirection;
	#endif
#endif
#ifdef USE_CLEARCOAT_NORMALMAP
	#ifdef USE_TANGENT
		mat3 tbn2 = mat3( normalize( vTangent ), normalize( vBitangent ), normal );
	#else
		mat3 tbn2 = getTangentFrame( - vViewPosition, normal, vClearcoatNormalMapUv );
	#endif
	#ifdef DOUBLE_SIDED
		tbn2[0] *= faceDirection;
		tbn2[1] *= faceDirection;
	#endif
#endif
vec3 nonPerturbedNormal = normal;`,normal_fragment_maps:`#ifdef USE_NORMALMAP_OBJECTSPACE
	normal = texture2D( normalMap, vNormalMapUv ).xyz * 2.0 - 1.0;
	#ifdef FLIP_SIDED
		normal = - normal;
	#endif
	#ifdef DOUBLE_SIDED
		normal = normal * faceDirection;
	#endif
	normal = normalize( normalMatrix * normal );
#elif defined( USE_NORMALMAP_TANGENTSPACE )
	vec3 mapN = texture2D( normalMap, vNormalMapUv ).xyz * 2.0 - 1.0;
	#if defined( USE_PACKED_NORMALMAP )
		mapN = vec3( mapN.xy, sqrt( saturate( 1.0 - dot( mapN.xy, mapN.xy ) ) ) );
	#endif
	mapN.xy *= normalScale;
	normal = normalize( tbn * mapN );
#elif defined( USE_BUMPMAP )
	normal = perturbNormalArb( - vViewPosition, normal, dHdxy_fwd(), faceDirection );
#endif`,normal_pars_fragment:`#ifndef FLAT_SHADED
	varying vec3 vNormal;
	#ifdef USE_TANGENT
		varying vec3 vTangent;
		varying vec3 vBitangent;
	#endif
#endif`,normal_pars_vertex:`#ifndef FLAT_SHADED
	varying vec3 vNormal;
	#ifdef USE_TANGENT
		varying vec3 vTangent;
		varying vec3 vBitangent;
	#endif
#endif`,normal_vertex:`#ifndef FLAT_SHADED
	vNormal = normalize( transformedNormal );
	#ifdef USE_TANGENT
		vTangent = normalize( transformedTangent );
		vBitangent = normalize( cross( vNormal, vTangent ) * tangent.w );
		#ifdef FLIP_SIDED
			vBitangent = - vBitangent;
		#endif
	#endif
#endif`,normalmap_pars_fragment:`#ifdef USE_NORMALMAP
	uniform sampler2D normalMap;
	uniform vec2 normalScale;
#endif
#ifdef USE_NORMALMAP_OBJECTSPACE
	uniform mat3 normalMatrix;
#endif
#if ! defined ( USE_TANGENT ) && ( defined ( USE_NORMALMAP_TANGENTSPACE ) || defined ( USE_CLEARCOAT_NORMALMAP ) || defined( USE_ANISOTROPY ) )
	mat3 getTangentFrame( vec3 eye_pos, vec3 surf_norm, vec2 uv ) {
		vec3 q0 = dFdx( eye_pos.xyz );
		vec3 q1 = dFdy( eye_pos.xyz );
		vec2 st0 = dFdx( uv.st );
		vec2 st1 = dFdy( uv.st );
		vec3 N = surf_norm;
		vec3 q1perp = cross( q1, N );
		vec3 q0perp = cross( N, q0 );
		vec3 T = q1perp * st0.x + q0perp * st1.x;
		vec3 B = q1perp * st0.y + q0perp * st1.y;
		float det = max( dot( T, T ), dot( B, B ) );
		float scale = ( det == 0.0 ) ? 0.0 : inversesqrt( det );
		return mat3( T * scale, B * scale, N );
	}
#endif`,clearcoat_normal_fragment_begin:`#ifdef USE_CLEARCOAT
	vec3 clearcoatNormal = nonPerturbedNormal;
#endif`,clearcoat_normal_fragment_maps:`#ifdef USE_CLEARCOAT_NORMALMAP
	vec3 clearcoatMapN = texture2D( clearcoatNormalMap, vClearcoatNormalMapUv ).xyz * 2.0 - 1.0;
	clearcoatMapN.xy *= clearcoatNormalScale;
	clearcoatNormal = normalize( tbn2 * clearcoatMapN );
#endif`,clearcoat_pars_fragment:`#ifdef USE_CLEARCOATMAP
	uniform sampler2D clearcoatMap;
#endif
#ifdef USE_CLEARCOAT_NORMALMAP
	uniform sampler2D clearcoatNormalMap;
	uniform vec2 clearcoatNormalScale;
#endif
#ifdef USE_CLEARCOAT_ROUGHNESSMAP
	uniform sampler2D clearcoatRoughnessMap;
#endif`,iridescence_pars_fragment:`#ifdef USE_IRIDESCENCEMAP
	uniform sampler2D iridescenceMap;
#endif
#ifdef USE_IRIDESCENCE_THICKNESSMAP
	uniform sampler2D iridescenceThicknessMap;
#endif`,opaque_fragment:`#ifdef OPAQUE
diffuseColor.a = 1.0;
#endif
#ifdef USE_TRANSMISSION
diffuseColor.a *= material.transmissionAlpha;
#endif
gl_FragColor = vec4( outgoingLight, diffuseColor.a );`,packing:`vec3 packNormalToRGB( const in vec3 normal ) {
	return normalize( normal ) * 0.5 + 0.5;
}
vec3 unpackRGBToNormal( const in vec3 rgb ) {
	return 2.0 * rgb.xyz - 1.0;
}
const float PackUpscale = 256. / 255.;const float UnpackDownscale = 255. / 256.;const float ShiftRight8 = 1. / 256.;
const float Inv255 = 1. / 255.;
const vec4 PackFactors = vec4( 1.0, 256.0, 256.0 * 256.0, 256.0 * 256.0 * 256.0 );
const vec2 UnpackFactors2 = vec2( UnpackDownscale, 1.0 / PackFactors.g );
const vec3 UnpackFactors3 = vec3( UnpackDownscale / PackFactors.rg, 1.0 / PackFactors.b );
const vec4 UnpackFactors4 = vec4( UnpackDownscale / PackFactors.rgb, 1.0 / PackFactors.a );
vec4 packDepthToRGBA( const in float v ) {
	if( v <= 0.0 )
		return vec4( 0., 0., 0., 0. );
	if( v >= 1.0 )
		return vec4( 1., 1., 1., 1. );
	float vuf;
	float af = modf( v * PackFactors.a, vuf );
	float bf = modf( vuf * ShiftRight8, vuf );
	float gf = modf( vuf * ShiftRight8, vuf );
	return vec4( vuf * Inv255, gf * PackUpscale, bf * PackUpscale, af );
}
vec3 packDepthToRGB( const in float v ) {
	if( v <= 0.0 )
		return vec3( 0., 0., 0. );
	if( v >= 1.0 )
		return vec3( 1., 1., 1. );
	float vuf;
	float bf = modf( v * PackFactors.b, vuf );
	float gf = modf( vuf * ShiftRight8, vuf );
	return vec3( vuf * Inv255, gf * PackUpscale, bf );
}
vec2 packDepthToRG( const in float v ) {
	if( v <= 0.0 )
		return vec2( 0., 0. );
	if( v >= 1.0 )
		return vec2( 1., 1. );
	float vuf;
	float gf = modf( v * 256., vuf );
	return vec2( vuf * Inv255, gf );
}
float unpackRGBAToDepth( const in vec4 v ) {
	return dot( v, UnpackFactors4 );
}
float unpackRGBToDepth( const in vec3 v ) {
	return dot( v, UnpackFactors3 );
}
float unpackRGToDepth( const in vec2 v ) {
	return v.r * UnpackFactors2.r + v.g * UnpackFactors2.g;
}
vec4 pack2HalfToRGBA( const in vec2 v ) {
	vec4 r = vec4( v.x, fract( v.x * 255.0 ), v.y, fract( v.y * 255.0 ) );
	return vec4( r.x - r.y / 255.0, r.y, r.z - r.w / 255.0, r.w );
}
vec2 unpackRGBATo2Half( const in vec4 v ) {
	return vec2( v.x + ( v.y / 255.0 ), v.z + ( v.w / 255.0 ) );
}
float viewZToOrthographicDepth( const in float viewZ, const in float near, const in float far ) {
	return ( viewZ + near ) / ( near - far );
}
float orthographicDepthToViewZ( const in float depth, const in float near, const in float far ) {
	#ifdef USE_REVERSED_DEPTH_BUFFER
	
		return depth * ( far - near ) - far;
	#else
		return depth * ( near - far ) - near;
	#endif
}
float viewZToPerspectiveDepth( const in float viewZ, const in float near, const in float far ) {
	return ( ( near + viewZ ) * far ) / ( ( far - near ) * viewZ );
}
float perspectiveDepthToViewZ( const in float depth, const in float near, const in float far ) {
	
	#ifdef USE_REVERSED_DEPTH_BUFFER
		return ( near * far ) / ( ( near - far ) * depth - near );
	#else
		return ( near * far ) / ( ( far - near ) * depth - far );
	#endif
}`,premultiplied_alpha_fragment:`#ifdef PREMULTIPLIED_ALPHA
	gl_FragColor.rgb *= gl_FragColor.a;
#endif`,project_vertex:`vec4 mvPosition = vec4( transformed, 1.0 );
#ifdef USE_BATCHING
	mvPosition = batchingMatrix * mvPosition;
#endif
#ifdef USE_INSTANCING
	mvPosition = instanceMatrix * mvPosition;
#endif
mvPosition = modelViewMatrix * mvPosition;
gl_Position = projectionMatrix * mvPosition;`,dithering_fragment:`#ifdef DITHERING
	gl_FragColor.rgb = dithering( gl_FragColor.rgb );
#endif`,dithering_pars_fragment:`#ifdef DITHERING
	vec3 dithering( vec3 color ) {
		float grid_position = rand( gl_FragCoord.xy );
		vec3 dither_shift_RGB = vec3( 0.25 / 255.0, -0.25 / 255.0, 0.25 / 255.0 );
		dither_shift_RGB = mix( 2.0 * dither_shift_RGB, -2.0 * dither_shift_RGB, grid_position );
		return color + dither_shift_RGB;
	}
#endif`,roughnessmap_fragment:`float roughnessFactor = roughness;
#ifdef USE_ROUGHNESSMAP
	vec4 texelRoughness = texture2D( roughnessMap, vRoughnessMapUv );
	roughnessFactor *= texelRoughness.g;
#endif`,roughnessmap_pars_fragment:`#ifdef USE_ROUGHNESSMAP
	uniform sampler2D roughnessMap;
#endif`,shadowmap_pars_fragment:`#if NUM_SPOT_LIGHT_COORDS > 0
	varying vec4 vSpotLightCoord[ NUM_SPOT_LIGHT_COORDS ];
#endif
#if NUM_SPOT_LIGHT_MAPS > 0
	uniform sampler2D spotLightMap[ NUM_SPOT_LIGHT_MAPS ];
#endif
#ifdef USE_SHADOWMAP
	#if NUM_SUN_LIGHT_SHADOWS > 0
		#define SUN_LIGHT_CASCADES 2
		#if defined( SHADOWMAP_TYPE_PCF )
			uniform sampler2DShadow sunShadowMap[ NUM_SUN_LIGHT_SHADOWS ];
		#else
			uniform sampler2D sunShadowMap[ NUM_SUN_LIGHT_SHADOWS ];
		#endif
		uniform mat4 sunShadowMatrix[ NUM_SUN_LIGHT_SHADOWS * SUN_LIGHT_CASCADES ];
		uniform vec4 sunShadowCascade[ NUM_SUN_LIGHT_SHADOWS * SUN_LIGHT_CASCADES ];
		varying vec4 vSunShadowWorldPosition;
		varying vec3 vSunShadowWorldNormal;
		struct SunLightShadow {
			float shadowIntensity;
			float shadowBias;
			float shadowNormalBias;
			float shadowRadius;
			vec2 shadowMapSize;
		};
		uniform SunLightShadow sunLightShadows[ NUM_SUN_LIGHT_SHADOWS ];
	#endif
	#if NUM_DIR_LIGHT_SHADOWS > 0
		#if defined( SHADOWMAP_TYPE_PCF )
			uniform sampler2DShadow directionalShadowMap[ NUM_DIR_LIGHT_SHADOWS ];
		#else
			uniform sampler2D directionalShadowMap[ NUM_DIR_LIGHT_SHADOWS ];
		#endif
		varying vec4 vDirectionalShadowCoord[ NUM_DIR_LIGHT_SHADOWS ];
		struct DirectionalLightShadow {
			float shadowIntensity;
			float shadowBias;
			float shadowNormalBias;
			float shadowRadius;
			vec2 shadowMapSize;
		};
		uniform DirectionalLightShadow directionalLightShadows[ NUM_DIR_LIGHT_SHADOWS ];
	#endif
	#if NUM_SPOT_LIGHT_SHADOWS > 0
		#if defined( SHADOWMAP_TYPE_PCF )
			uniform sampler2DShadow spotShadowMap[ NUM_SPOT_LIGHT_SHADOWS ];
		#else
			uniform sampler2D spotShadowMap[ NUM_SPOT_LIGHT_SHADOWS ];
		#endif
		struct SpotLightShadow {
			float shadowIntensity;
			float shadowBias;
			float shadowNormalBias;
			float shadowRadius;
			vec2 shadowMapSize;
		};
		uniform SpotLightShadow spotLightShadows[ NUM_SPOT_LIGHT_SHADOWS ];
	#endif
	#if NUM_POINT_LIGHT_SHADOWS > 0
		#if defined( SHADOWMAP_TYPE_PCF )
			uniform samplerCubeShadow pointShadowMap[ NUM_POINT_LIGHT_SHADOWS ];
		#elif defined( SHADOWMAP_TYPE_BASIC )
			uniform samplerCube pointShadowMap[ NUM_POINT_LIGHT_SHADOWS ];
		#endif
		varying vec4 vPointShadowCoord[ NUM_POINT_LIGHT_SHADOWS ];
		struct PointLightShadow {
			float shadowIntensity;
			float shadowBias;
			float shadowNormalBias;
			float shadowRadius;
			vec2 shadowMapSize;
			float shadowCameraNear;
			float shadowCameraFar;
		};
		uniform PointLightShadow pointLightShadows[ NUM_POINT_LIGHT_SHADOWS ];
	#endif
	#if defined( SHADOWMAP_TYPE_PCF )
		float interleavedGradientNoise( vec2 position ) {
			return fract( 52.9829189 * fract( dot( position, vec2( 0.06711056, 0.00583715 ) ) ) );
		}
		vec2 vogelDiskSample( int sampleIndex, int samplesCount, float phi ) {
			const float goldenAngle = 2.399963229728653;
			float r = sqrt( ( float( sampleIndex ) + 0.5 ) / float( samplesCount ) );
			float theta = float( sampleIndex ) * goldenAngle + phi;
			return vec2( cos( theta ), sin( theta ) ) * r;
		}
	#endif
	#if defined( SHADOWMAP_TYPE_PCF )
		float getShadow( sampler2DShadow shadowMap, vec2 shadowMapSize, float shadowIntensity, float shadowBias, float shadowRadius, vec4 shadowCoord ) {
			float shadow = 1.0;
			shadowCoord.xyz /= shadowCoord.w;
			#ifdef USE_REVERSED_DEPTH_BUFFER
				shadowCoord.z -= shadowBias;
			#else
				shadowCoord.z += shadowBias;
			#endif
			bool inFrustum = shadowCoord.x >= 0.0 && shadowCoord.x <= 1.0 && shadowCoord.y >= 0.0 && shadowCoord.y <= 1.0;
			bool frustumTest = inFrustum && shadowCoord.z <= 1.0;
			if ( frustumTest ) {
				vec2 texelSize = vec2( 1.0 ) / shadowMapSize;
				vec2 radius = shadowRadius * texelSize;
				float phi = interleavedGradientNoise( gl_FragCoord.xy ) * PI2;
				shadow = (
					texture( shadowMap, vec3( shadowCoord.xy + vogelDiskSample( 0, 5, phi ) * radius, shadowCoord.z ) ) +
					texture( shadowMap, vec3( shadowCoord.xy + vogelDiskSample( 1, 5, phi ) * radius, shadowCoord.z ) ) +
					texture( shadowMap, vec3( shadowCoord.xy + vogelDiskSample( 2, 5, phi ) * radius, shadowCoord.z ) ) +
					texture( shadowMap, vec3( shadowCoord.xy + vogelDiskSample( 3, 5, phi ) * radius, shadowCoord.z ) ) +
					texture( shadowMap, vec3( shadowCoord.xy + vogelDiskSample( 4, 5, phi ) * radius, shadowCoord.z ) )
				) * 0.2;
			}
			return mix( 1.0, shadow, shadowIntensity );
		}
	#elif defined( SHADOWMAP_TYPE_VSM )
		float getShadow( sampler2D shadowMap, vec2 shadowMapSize, float shadowIntensity, float shadowBias, float shadowRadius, vec4 shadowCoord ) {
			float shadow = 1.0;
			shadowCoord.xyz /= shadowCoord.w;
			#ifdef USE_REVERSED_DEPTH_BUFFER
				shadowCoord.z -= shadowBias;
			#else
				shadowCoord.z += shadowBias;
			#endif
			bool inFrustum = shadowCoord.x >= 0.0 && shadowCoord.x <= 1.0 && shadowCoord.y >= 0.0 && shadowCoord.y <= 1.0;
			bool frustumTest = inFrustum && shadowCoord.z <= 1.0;
			if ( frustumTest ) {
				vec2 distribution = textureLod( shadowMap, shadowCoord.xy, 0.0 ).rg;
				float mean = distribution.x;
				float variance = distribution.y * distribution.y;
				#ifdef USE_REVERSED_DEPTH_BUFFER
					float hard_shadow = step( mean, shadowCoord.z );
				#else
					float hard_shadow = step( shadowCoord.z, mean );
				#endif
				
				if ( hard_shadow == 1.0 ) {
					shadow = 1.0;
				} else {
					variance = max( variance, 0.0000001 );
					float d = shadowCoord.z - mean;
					float p_max = variance / ( variance + d * d );
					p_max = clamp( ( p_max - 0.3 ) / 0.65, 0.0, 1.0 );
					shadow = max( hard_shadow, p_max );
				}
			}
			return mix( 1.0, shadow, shadowIntensity );
		}
	#else
		float getShadow( sampler2D shadowMap, vec2 shadowMapSize, float shadowIntensity, float shadowBias, float shadowRadius, vec4 shadowCoord ) {
			float shadow = 1.0;
			shadowCoord.xyz /= shadowCoord.w;
			#ifdef USE_REVERSED_DEPTH_BUFFER
				shadowCoord.z -= shadowBias;
			#else
				shadowCoord.z += shadowBias;
			#endif
			bool inFrustum = shadowCoord.x >= 0.0 && shadowCoord.x <= 1.0 && shadowCoord.y >= 0.0 && shadowCoord.y <= 1.0;
			bool frustumTest = inFrustum && shadowCoord.z <= 1.0;
			if ( frustumTest ) {
				float depth = textureLod( shadowMap, shadowCoord.xy, 0.0 ).r;
				#ifdef USE_REVERSED_DEPTH_BUFFER
					shadow = step( depth, shadowCoord.z );
				#else
					shadow = step( shadowCoord.z, depth );
				#endif
			}
			return mix( 1.0, shadow, shadowIntensity );
		}
	#endif
	#if NUM_SUN_LIGHT_SHADOWS > 0
		float getSunShadow(
			#if defined( SHADOWMAP_TYPE_PCF )
				sampler2DShadow shadowMap,
			#else
				sampler2D shadowMap,
			#endif
			SunLightShadow sunLightShadow,
			int shadowIndex
		) {
			vec4 shadowWorldPosition = vec4( vSunShadowWorldPosition.xyz + vSunShadowWorldNormal * sunLightShadow.shadowNormalBias, 1.0 );
			float viewDepth = vSunShadowWorldPosition.w;
			int cascadeOffset = shadowIndex * SUN_LIGHT_CASCADES;
			float shadow = 1.0;
			for ( int i = SUN_LIGHT_CASCADES - 1; i >= 0; i -- ) {
				vec4 cascade = sunShadowCascade[ cascadeOffset + i ];
				if ( viewDepth >= cascade.x && viewDepth < cascade.y ) {
					float cascadeShadow = getShadow(
						shadowMap,
						sunLightShadow.shadowMapSize,
						sunLightShadow.shadowIntensity,
						sunLightShadow.shadowBias,
						sunLightShadow.shadowRadius,
						sunShadowMatrix[ cascadeOffset + i ] * shadowWorldPosition
					);
					shadow = mix( cascadeShadow, shadow, smoothstep( cascade.z, cascade.y, viewDepth ) );
				}
			}
			return shadow;
		}
	#endif
	#if NUM_POINT_LIGHT_SHADOWS > 0
	#if defined( SHADOWMAP_TYPE_PCF )
	float getPointShadow( samplerCubeShadow shadowMap, vec2 shadowMapSize, float shadowIntensity, float shadowBias, float shadowRadius, vec4 shadowCoord, float shadowCameraNear, float shadowCameraFar ) {
		float shadow = 1.0;
		vec3 lightToPosition = shadowCoord.xyz;
		vec3 bd3D = normalize( lightToPosition );
		vec3 absVec = abs( lightToPosition );
		float viewSpaceZ = max( max( absVec.x, absVec.y ), absVec.z );
		if ( viewSpaceZ - shadowCameraFar <= 0.0 && viewSpaceZ - shadowCameraNear >= 0.0 ) {
			float lightDistance = length( lightToPosition );
			float depthRange = shadowCameraFar - shadowCameraNear;
			#ifdef USE_REVERSED_DEPTH_BUFFER
				float depthA = - shadowCameraNear / depthRange - shadowBias;
				float depthB = shadowCameraNear * shadowCameraFar / ( depthRange * lightDistance );
			#else
				float depthA = shadowCameraFar / depthRange + shadowBias;
				float depthB = - shadowCameraNear * shadowCameraFar / ( depthRange * lightDistance );
			#endif
			float texelSize = shadowRadius / shadowMapSize.x;
			vec3 absDir = abs( bd3D );
			vec3 tangent = absDir.x > absDir.z ? vec3( 0.0, 1.0, 0.0 ) : vec3( 1.0, 0.0, 0.0 );
			tangent = normalize( cross( bd3D, tangent ) );
			vec3 bitangent = cross( bd3D, tangent );
			float phi = interleavedGradientNoise( gl_FragCoord.xy ) * PI2;
			shadow = 0.0;
			for ( int i = 0; i < 5; i ++ ) {
				vec2 offset = vogelDiskSample( i, 5, phi );
				vec3 direction = bd3D + ( tangent * offset.x + bitangent * offset.y ) * texelSize;
				vec3 absDirection = abs( direction );
				float dp = depthA + depthB / max( max( absDirection.x, absDirection.y ), absDirection.z );
				shadow += texture( shadowMap, vec4( direction, dp ) );
			}
			shadow *= 0.2;
		}
		return mix( 1.0, shadow, shadowIntensity );
	}
	#elif defined( SHADOWMAP_TYPE_BASIC )
	float getPointShadow( samplerCube shadowMap, vec2 shadowMapSize, float shadowIntensity, float shadowBias, float shadowRadius, vec4 shadowCoord, float shadowCameraNear, float shadowCameraFar ) {
		float shadow = 1.0;
		vec3 lightToPosition = shadowCoord.xyz;
		vec3 absVec = abs( lightToPosition );
		float viewSpaceZ = max( max( absVec.x, absVec.y ), absVec.z );
		if ( viewSpaceZ - shadowCameraFar <= 0.0 && viewSpaceZ - shadowCameraNear >= 0.0 ) {
			float dp = ( shadowCameraFar * ( viewSpaceZ - shadowCameraNear ) ) / ( viewSpaceZ * ( shadowCameraFar - shadowCameraNear ) );
			dp += shadowBias;
			vec3 bd3D = normalize( lightToPosition );
			float depth = textureLod( shadowMap, bd3D, 0.0 ).r;
			#ifdef USE_REVERSED_DEPTH_BUFFER
				depth = 1.0 - depth;
			#endif
			shadow = step( dp, depth );
		}
		return mix( 1.0, shadow, shadowIntensity );
	}
	#endif
	#endif
#endif`,shadowmap_pars_vertex:`#if NUM_SPOT_LIGHT_COORDS > 0
	uniform mat4 spotLightMatrix[ NUM_SPOT_LIGHT_COORDS ];
	varying vec4 vSpotLightCoord[ NUM_SPOT_LIGHT_COORDS ];
#endif
#ifdef USE_SHADOWMAP
	#if NUM_SUN_LIGHT_SHADOWS > 0
		varying vec4 vSunShadowWorldPosition;
		varying vec3 vSunShadowWorldNormal;
	#endif
	#if NUM_DIR_LIGHT_SHADOWS > 0
		uniform mat4 directionalShadowMatrix[ NUM_DIR_LIGHT_SHADOWS ];
		varying vec4 vDirectionalShadowCoord[ NUM_DIR_LIGHT_SHADOWS ];
		struct DirectionalLightShadow {
			float shadowIntensity;
			float shadowBias;
			float shadowNormalBias;
			float shadowRadius;
			vec2 shadowMapSize;
		};
		uniform DirectionalLightShadow directionalLightShadows[ NUM_DIR_LIGHT_SHADOWS ];
	#endif
	#if NUM_SPOT_LIGHT_SHADOWS > 0
		struct SpotLightShadow {
			float shadowIntensity;
			float shadowBias;
			float shadowNormalBias;
			float shadowRadius;
			vec2 shadowMapSize;
		};
		uniform SpotLightShadow spotLightShadows[ NUM_SPOT_LIGHT_SHADOWS ];
	#endif
	#if NUM_POINT_LIGHT_SHADOWS > 0
		uniform mat4 pointShadowMatrix[ NUM_POINT_LIGHT_SHADOWS ];
		varying vec4 vPointShadowCoord[ NUM_POINT_LIGHT_SHADOWS ];
		struct PointLightShadow {
			float shadowIntensity;
			float shadowBias;
			float shadowNormalBias;
			float shadowRadius;
			vec2 shadowMapSize;
			float shadowCameraNear;
			float shadowCameraFar;
		};
		uniform PointLightShadow pointLightShadows[ NUM_POINT_LIGHT_SHADOWS ];
	#endif
#endif`,shadowmap_vertex:`#if ( defined( USE_SHADOWMAP ) && ( NUM_DIR_LIGHT_SHADOWS > 0 || NUM_SUN_LIGHT_SHADOWS > 0 || NUM_POINT_LIGHT_SHADOWS > 0 ) ) || ( NUM_SPOT_LIGHT_COORDS > 0 )
	#ifdef HAS_NORMAL
		vec3 shadowWorldNormal = transformNormalByInverseViewMatrix( transformedNormal, viewMatrix );
	#else
		vec3 shadowWorldNormal = vec3( 0.0 );
	#endif
	vec4 shadowWorldPosition;
#endif
#if defined( USE_SHADOWMAP )
	#if NUM_SUN_LIGHT_SHADOWS > 0
		vSunShadowWorldPosition = vec4( worldPosition.xyz, - mvPosition.z );
		vSunShadowWorldNormal = shadowWorldNormal;
	#endif
	#if NUM_DIR_LIGHT_SHADOWS > 0
		#pragma unroll_loop_start
		for ( int i = 0; i < NUM_DIR_LIGHT_SHADOWS; i ++ ) {
			shadowWorldPosition = worldPosition + vec4( shadowWorldNormal * directionalLightShadows[ i ].shadowNormalBias, 0 );
			vDirectionalShadowCoord[ i ] = directionalShadowMatrix[ i ] * shadowWorldPosition;
		}
		#pragma unroll_loop_end
	#endif
	#if NUM_POINT_LIGHT_SHADOWS > 0
		#pragma unroll_loop_start
		for ( int i = 0; i < NUM_POINT_LIGHT_SHADOWS; i ++ ) {
			shadowWorldPosition = worldPosition + vec4( shadowWorldNormal * pointLightShadows[ i ].shadowNormalBias, 0 );
			vPointShadowCoord[ i ] = pointShadowMatrix[ i ] * shadowWorldPosition;
		}
		#pragma unroll_loop_end
	#endif
#endif
#if NUM_SPOT_LIGHT_COORDS > 0
	#pragma unroll_loop_start
	for ( int i = 0; i < NUM_SPOT_LIGHT_COORDS; i ++ ) {
		shadowWorldPosition = worldPosition;
		#if ( defined( USE_SHADOWMAP ) && UNROLLED_LOOP_INDEX < NUM_SPOT_LIGHT_SHADOWS )
			shadowWorldPosition.xyz += shadowWorldNormal * spotLightShadows[ i ].shadowNormalBias;
		#endif
		vSpotLightCoord[ i ] = spotLightMatrix[ i ] * shadowWorldPosition;
	}
	#pragma unroll_loop_end
#endif`,shadowmask_pars_fragment:`float getShadowMask() {
	float shadow = 1.0;
	#ifdef USE_SHADOWMAP
	#if NUM_SUN_LIGHT_SHADOWS > 0
	SunLightShadow sunLight;
	#pragma unroll_loop_start
	for ( int i = 0; i < NUM_SUN_LIGHT_SHADOWS; i ++ ) {
		sunLight = sunLightShadows[ i ];
		shadow *= receiveShadow ? getSunShadow( sunShadowMap[ i ], sunLight, UNROLLED_LOOP_INDEX ) : 1.0;
	}
	#pragma unroll_loop_end
	#endif
	#if NUM_DIR_LIGHT_SHADOWS > 0
	DirectionalLightShadow directionalLight;
	#pragma unroll_loop_start
	for ( int i = 0; i < NUM_DIR_LIGHT_SHADOWS; i ++ ) {
		directionalLight = directionalLightShadows[ i ];
		shadow *= receiveShadow ? getShadow( directionalShadowMap[ i ], directionalLight.shadowMapSize, directionalLight.shadowIntensity, directionalLight.shadowBias, directionalLight.shadowRadius, vDirectionalShadowCoord[ i ] ) : 1.0;
	}
	#pragma unroll_loop_end
	#endif
	#if NUM_SPOT_LIGHT_SHADOWS > 0
	SpotLightShadow spotLight;
	#pragma unroll_loop_start
	for ( int i = 0; i < NUM_SPOT_LIGHT_SHADOWS; i ++ ) {
		spotLight = spotLightShadows[ i ];
		shadow *= receiveShadow ? getShadow( spotShadowMap[ i ], spotLight.shadowMapSize, spotLight.shadowIntensity, spotLight.shadowBias, spotLight.shadowRadius, vSpotLightCoord[ i ] ) : 1.0;
	}
	#pragma unroll_loop_end
	#endif
	#if NUM_POINT_LIGHT_SHADOWS > 0 && ( defined( SHADOWMAP_TYPE_PCF ) || defined( SHADOWMAP_TYPE_BASIC ) )
	PointLightShadow pointLight;
	#pragma unroll_loop_start
	for ( int i = 0; i < NUM_POINT_LIGHT_SHADOWS; i ++ ) {
		pointLight = pointLightShadows[ i ];
		shadow *= receiveShadow ? getPointShadow( pointShadowMap[ i ], pointLight.shadowMapSize, pointLight.shadowIntensity, pointLight.shadowBias, pointLight.shadowRadius, vPointShadowCoord[ i ], pointLight.shadowCameraNear, pointLight.shadowCameraFar ) : 1.0;
	}
	#pragma unroll_loop_end
	#endif
	#endif
	return shadow;
}`,skinbase_vertex:`#ifdef USE_SKINNING
	mat4 boneMatX = getBoneMatrix( skinIndex.x );
	mat4 boneMatY = getBoneMatrix( skinIndex.y );
	mat4 boneMatZ = getBoneMatrix( skinIndex.z );
	mat4 boneMatW = getBoneMatrix( skinIndex.w );
#endif`,skinning_pars_vertex:`#ifdef USE_SKINNING
	uniform mat4 bindMatrix;
	uniform mat4 bindMatrixInverse;
	uniform highp sampler2D boneTexture;
	mat4 getBoneMatrix( const in float i ) {
		int size = textureSize( boneTexture, 0 ).x;
		int j = int( i ) * 4;
		int x = j % size;
		int y = j / size;
		vec4 v1 = texelFetch( boneTexture, ivec2( x, y ), 0 );
		vec4 v2 = texelFetch( boneTexture, ivec2( x + 1, y ), 0 );
		vec4 v3 = texelFetch( boneTexture, ivec2( x + 2, y ), 0 );
		vec4 v4 = texelFetch( boneTexture, ivec2( x + 3, y ), 0 );
		return mat4( v1, v2, v3, v4 );
	}
#endif`,skinning_vertex:`#ifdef USE_SKINNING
	vec4 skinVertex = bindMatrix * vec4( transformed, 1.0 );
	vec4 skinned = vec4( 0.0 );
	skinned += boneMatX * skinVertex * skinWeight.x;
	skinned += boneMatY * skinVertex * skinWeight.y;
	skinned += boneMatZ * skinVertex * skinWeight.z;
	skinned += boneMatW * skinVertex * skinWeight.w;
	transformed = ( bindMatrixInverse * skinned ).xyz;
#endif`,skinnormal_vertex:`#ifdef USE_SKINNING
	mat4 skinMatrix = mat4( 0.0 );
	skinMatrix += skinWeight.x * boneMatX;
	skinMatrix += skinWeight.y * boneMatY;
	skinMatrix += skinWeight.z * boneMatZ;
	skinMatrix += skinWeight.w * boneMatW;
	skinMatrix = bindMatrixInverse * skinMatrix * bindMatrix;
	objectNormal = vec4( skinMatrix * vec4( objectNormal, 0.0 ) ).xyz;
	#ifdef USE_TANGENT
		objectTangent = vec4( skinMatrix * vec4( objectTangent, 0.0 ) ).xyz;
	#endif
#endif`,specularmap_fragment:`float specularStrength;
#ifdef USE_SPECULARMAP
	vec4 texelSpecular = texture2D( specularMap, vSpecularMapUv );
	specularStrength = texelSpecular.r;
#else
	specularStrength = 1.0;
#endif`,specularmap_pars_fragment:`#ifdef USE_SPECULARMAP
	uniform sampler2D specularMap;
#endif`,tonemapping_fragment:`#if defined( TONE_MAPPING )
	gl_FragColor.rgb = toneMapping( gl_FragColor.rgb );
#endif`,tonemapping_pars_fragment:`#ifndef saturate
#define saturate( a ) clamp( a, 0.0, 1.0 )
#endif
uniform float toneMappingExposure;
vec3 LinearToneMapping( vec3 color ) {
	return saturate( toneMappingExposure * color );
}
vec3 ReinhardToneMapping( vec3 color ) {
	color *= toneMappingExposure;
	return saturate( color / ( vec3( 1.0 ) + color ) );
}
vec3 CineonToneMapping( vec3 color ) {
	color *= toneMappingExposure;
	color = max( vec3( 0.0 ), color - 0.004 );
	return pow( ( color * ( 6.2 * color + 0.5 ) ) / ( color * ( 6.2 * color + 1.7 ) + 0.06 ), vec3( 2.2 ) );
}
vec3 RRTAndODTFit( vec3 v ) {
	vec3 a = v * ( v + 0.0245786 ) - 0.000090537;
	vec3 b = v * ( 0.983729 * v + 0.4329510 ) + 0.238081;
	return a / b;
}
vec3 ACESFilmicToneMapping( vec3 color ) {
	const mat3 ACESInputMat = mat3(
		vec3( 0.59719, 0.07600, 0.02840 ),		vec3( 0.35458, 0.90834, 0.13383 ),
		vec3( 0.04823, 0.01566, 0.83777 )
	);
	const mat3 ACESOutputMat = mat3(
		vec3(  1.60475, -0.10208, -0.00327 ),		vec3( -0.53108,  1.10813, -0.07276 ),
		vec3( -0.07367, -0.00605,  1.07602 )
	);
	color *= toneMappingExposure / 0.6;
	color = ACESInputMat * color;
	color = RRTAndODTFit( color );
	color = ACESOutputMat * color;
	return saturate( color );
}
const mat3 LINEAR_REC2020_TO_LINEAR_SRGB = mat3(
	vec3( 1.6605, - 0.1246, - 0.0182 ),
	vec3( - 0.5876, 1.1329, - 0.1006 ),
	vec3( - 0.0728, - 0.0083, 1.1187 )
);
const mat3 LINEAR_SRGB_TO_LINEAR_REC2020 = mat3(
	vec3( 0.6274, 0.0691, 0.0164 ),
	vec3( 0.3293, 0.9195, 0.0880 ),
	vec3( 0.0433, 0.0113, 0.8956 )
);
vec3 agxDefaultContrastApprox( vec3 x ) {
	vec3 x2 = x * x;
	vec3 x4 = x2 * x2;
	return + 15.5 * x4 * x2
		- 40.14 * x4 * x
		+ 31.96 * x4
		- 6.868 * x2 * x
		+ 0.4298 * x2
		+ 0.1191 * x
		- 0.00232;
}
vec3 AgXToneMapping( vec3 color ) {
	const mat3 AgXInsetMatrix = mat3(
		vec3( 0.856627153315983, 0.137318972929847, 0.11189821299995 ),
		vec3( 0.0951212405381588, 0.761241990602591, 0.0767994186031903 ),
		vec3( 0.0482516061458583, 0.101439036467562, 0.811302368396859 )
	);
	const mat3 AgXOutsetMatrix = mat3(
		vec3( 1.1271005818144368, - 0.1413297634984383, - 0.14132976349843826 ),
		vec3( - 0.11060664309660323, 1.157823702216272, - 0.11060664309660294 ),
		vec3( - 0.016493938717834573, - 0.016493938717834257, 1.2519364065950405 )
	);
	const float AgxMinEv = - 12.47393;	const float AgxMaxEv = 4.026069;
	color *= toneMappingExposure;
	color = LINEAR_SRGB_TO_LINEAR_REC2020 * color;
	color = AgXInsetMatrix * color;
	color = max( color, 1e-10 );	color = log2( color );
	color = ( color - AgxMinEv ) / ( AgxMaxEv - AgxMinEv );
	color = clamp( color, 0.0, 1.0 );
	color = agxDefaultContrastApprox( color );
	color = AgXOutsetMatrix * color;
	color = pow( max( vec3( 0.0 ), color ), vec3( 2.2 ) );
	color = LINEAR_REC2020_TO_LINEAR_SRGB * color;
	color = clamp( color, 0.0, 1.0 );
	return color;
}
vec3 NeutralToneMapping( vec3 color ) {
	const float StartCompression = 0.8 - 0.04;
	const float Desaturation = 0.15;
	color *= toneMappingExposure;
	float x = min( color.r, min( color.g, color.b ) );
	float offset = x < 0.08 ? x - 6.25 * x * x : 0.04;
	color -= offset;
	float peak = max( color.r, max( color.g, color.b ) );
	if ( peak < StartCompression ) return color;
	float d = 1. - StartCompression;
	float newPeak = 1. - d * d / ( peak + d - StartCompression );
	color *= newPeak / peak;
	float g = 1. - 1. / ( Desaturation * ( peak - newPeak ) + 1. );
	return mix( color, vec3( newPeak ), g );
}
vec3 CustomToneMapping( vec3 color ) { return color; }`,transmission_fragment:`#ifdef USE_TRANSMISSION
	material.transmission = transmission;
	material.transmissionAlpha = 1.0;
	material.thickness = thickness;
	material.attenuationDistance = attenuationDistance;
	material.attenuationColor = attenuationColor;
	#ifdef USE_TRANSMISSIONMAP
		material.transmission *= texture2D( transmissionMap, vTransmissionMapUv ).r;
	#endif
	#ifdef USE_THICKNESSMAP
		material.thickness *= texture2D( thicknessMap, vThicknessMapUv ).g;
	#endif
	vec3 pos = vWorldPosition;
	vec3 v = normalize( cameraPosition - pos );
	vec3 n = transformNormalByInverseViewMatrix( normal, viewMatrix );
	vec4 transmitted = getIBLVolumeRefraction(
		n, v, material.roughness, material.diffuseContribution, material.specularColorBlended, material.specularF90,
		pos, modelMatrix, viewMatrix, projectionMatrix, material.dispersion, material.ior, material.thickness,
		material.attenuationColor, material.attenuationDistance );
	material.transmissionAlpha = mix( material.transmissionAlpha, transmitted.a, material.transmission );
	totalDiffuse = mix( totalDiffuse, transmitted.rgb, material.transmission );
#endif`,transmission_pars_fragment:`#ifdef USE_TRANSMISSION
	uniform float transmission;
	uniform float thickness;
	uniform float attenuationDistance;
	uniform vec3 attenuationColor;
	#ifdef USE_TRANSMISSIONMAP
		uniform sampler2D transmissionMap;
	#endif
	#ifdef USE_THICKNESSMAP
		uniform sampler2D thicknessMap;
	#endif
	uniform vec2 transmissionSamplerSize;
	uniform sampler2D transmissionSamplerMap;
	uniform mat4 modelMatrix;
	uniform mat4 projectionMatrix;
	varying vec3 vWorldPosition;
	float w0( float a ) {
		return ( 1.0 / 6.0 ) * ( a * ( a * ( - a + 3.0 ) - 3.0 ) + 1.0 );
	}
	float w1( float a ) {
		return ( 1.0 / 6.0 ) * ( a *  a * ( 3.0 * a - 6.0 ) + 4.0 );
	}
	float w2( float a ){
		return ( 1.0 / 6.0 ) * ( a * ( a * ( - 3.0 * a + 3.0 ) + 3.0 ) + 1.0 );
	}
	float w3( float a ) {
		return ( 1.0 / 6.0 ) * ( a * a * a );
	}
	float g0( float a ) {
		return w0( a ) + w1( a );
	}
	float g1( float a ) {
		return w2( a ) + w3( a );
	}
	float h0( float a ) {
		return - 1.0 + w1( a ) / ( w0( a ) + w1( a ) );
	}
	float h1( float a ) {
		return 1.0 + w3( a ) / ( w2( a ) + w3( a ) );
	}
	vec4 bicubic( sampler2D tex, vec2 uv, vec4 texelSize, float lod ) {
		uv = uv * texelSize.zw + 0.5;
		vec2 iuv = floor( uv );
		vec2 fuv = fract( uv );
		float g0x = g0( fuv.x );
		float g1x = g1( fuv.x );
		float h0x = h0( fuv.x );
		float h1x = h1( fuv.x );
		float h0y = h0( fuv.y );
		float h1y = h1( fuv.y );
		vec2 p0 = ( vec2( iuv.x + h0x, iuv.y + h0y ) - 0.5 ) * texelSize.xy;
		vec2 p1 = ( vec2( iuv.x + h1x, iuv.y + h0y ) - 0.5 ) * texelSize.xy;
		vec2 p2 = ( vec2( iuv.x + h0x, iuv.y + h1y ) - 0.5 ) * texelSize.xy;
		vec2 p3 = ( vec2( iuv.x + h1x, iuv.y + h1y ) - 0.5 ) * texelSize.xy;
		return g0( fuv.y ) * ( g0x * textureLod( tex, p0, lod ) + g1x * textureLod( tex, p1, lod ) ) +
			g1( fuv.y ) * ( g0x * textureLod( tex, p2, lod ) + g1x * textureLod( tex, p3, lod ) );
	}
	vec4 textureBicubic( sampler2D sampler, vec2 uv, float lod ) {
		vec2 fLodSize = vec2( textureSize( sampler, int( lod ) ) );
		vec2 cLodSize = vec2( textureSize( sampler, int( lod + 1.0 ) ) );
		vec2 fLodSizeInv = 1.0 / fLodSize;
		vec2 cLodSizeInv = 1.0 / cLodSize;
		vec4 fSample = bicubic( sampler, uv, vec4( fLodSizeInv, fLodSize ), floor( lod ) );
		vec4 cSample = bicubic( sampler, uv, vec4( cLodSizeInv, cLodSize ), ceil( lod ) );
		return mix( fSample, cSample, fract( lod ) );
	}
	vec3 getVolumeTransmissionRay( const in vec3 n, const in vec3 v, const in float thickness, const in float ior, const in mat4 modelMatrix ) {
		vec3 refractionVector = refract( - v, normalize( n ), 1.0 / ior );
		vec3 modelScale;
		modelScale.x = length( vec3( modelMatrix[ 0 ].xyz ) );
		modelScale.y = length( vec3( modelMatrix[ 1 ].xyz ) );
		modelScale.z = length( vec3( modelMatrix[ 2 ].xyz ) );
		return normalize( refractionVector ) * thickness * modelScale;
	}
	float applyIorToRoughness( const in float roughness, const in float ior ) {
		return roughness * clamp( ior * 2.0 - 2.0, 0.0, 1.0 );
	}
	vec4 getTransmissionSample( const in vec2 fragCoord, const in float roughness, const in float ior ) {
		float lod = log2( transmissionSamplerSize.x ) * applyIorToRoughness( roughness, ior );
		return textureBicubic( transmissionSamplerMap, fragCoord.xy, lod );
	}
	vec3 volumeAttenuation( const in float transmissionDistance, const in vec3 attenuationColor, const in float attenuationDistance ) {
		if ( isinf( attenuationDistance ) ) {
			return vec3( 1.0 );
		} else {
			vec3 attenuationCoefficient = -log( attenuationColor ) / attenuationDistance;
			vec3 transmittance = exp( - attenuationCoefficient * transmissionDistance );			return transmittance;
		}
	}
	vec4 getIBLVolumeRefraction( const in vec3 n, const in vec3 v, const in float roughness, const in vec3 diffuseColor,
		const in vec3 specularColor, const in float specularF90, const in vec3 position, const in mat4 modelMatrix,
		const in mat4 viewMatrix, const in mat4 projMatrix, const in float dispersion, const in float ior, const in float thickness,
		const in vec3 attenuationColor, const in float attenuationDistance ) {
		vec4 transmittedLight;
		vec3 transmittance;
		#ifdef USE_DISPERSION
			float halfSpread = ( ior - 1.0 ) * 0.025 * dispersion;
			vec3 iors = vec3( ior - halfSpread, ior, ior + halfSpread );
			for ( int i = 0; i < 3; i ++ ) {
				vec3 transmissionRay = getVolumeTransmissionRay( n, v, thickness, iors[ i ], modelMatrix );
				vec3 refractedRayExit = position + transmissionRay;
				vec4 ndcPos = projMatrix * viewMatrix * vec4( refractedRayExit, 1.0 );
				vec2 refractionCoords = ndcPos.xy / ndcPos.w;
				refractionCoords += 1.0;
				refractionCoords /= 2.0;
				vec4 transmissionSample = getTransmissionSample( refractionCoords, roughness, iors[ i ] );
				transmittedLight[ i ] = transmissionSample[ i ];
				transmittedLight.a += transmissionSample.a;
				transmittance[ i ] = diffuseColor[ i ] * volumeAttenuation( length( transmissionRay ), attenuationColor, attenuationDistance )[ i ];
			}
			transmittedLight.a /= 3.0;
		#else
			vec3 transmissionRay = getVolumeTransmissionRay( n, v, thickness, ior, modelMatrix );
			vec3 refractedRayExit = position + transmissionRay;
			vec4 ndcPos = projMatrix * viewMatrix * vec4( refractedRayExit, 1.0 );
			vec2 refractionCoords = ndcPos.xy / ndcPos.w;
			refractionCoords += 1.0;
			refractionCoords /= 2.0;
			transmittedLight = getTransmissionSample( refractionCoords, roughness, ior );
			transmittance = diffuseColor * volumeAttenuation( length( transmissionRay ), attenuationColor, attenuationDistance );
		#endif
		vec3 attenuatedColor = transmittance * transmittedLight.rgb;
		vec3 F = EnvironmentBRDF( n, v, specularColor, specularF90, roughness );
		float transmittanceFactor = ( transmittance.r + transmittance.g + transmittance.b ) / 3.0;
		return vec4( ( 1.0 - F ) * attenuatedColor, 1.0 - ( 1.0 - transmittedLight.a ) * transmittanceFactor );
	}
#endif`,uv_pars_fragment:`#if defined( USE_UV ) || defined( USE_ANISOTROPY )
	varying vec2 vUv;
#endif
#ifdef USE_MAP
	varying vec2 vMapUv;
#endif
#ifdef USE_ALPHAMAP
	varying vec2 vAlphaMapUv;
#endif
#ifdef USE_LIGHTMAP
	varying vec2 vLightMapUv;
#endif
#ifdef USE_AOMAP
	varying vec2 vAoMapUv;
#endif
#ifdef USE_BUMPMAP
	varying vec2 vBumpMapUv;
#endif
#ifdef USE_NORMALMAP
	varying vec2 vNormalMapUv;
#endif
#ifdef USE_EMISSIVEMAP
	varying vec2 vEmissiveMapUv;
#endif
#ifdef USE_METALNESSMAP
	varying vec2 vMetalnessMapUv;
#endif
#ifdef USE_ROUGHNESSMAP
	varying vec2 vRoughnessMapUv;
#endif
#ifdef USE_DIFFUSE_ROUGHNESSMAP
	varying vec2 vDiffuseRoughnessMapUv;
#endif
#ifdef USE_ANISOTROPYMAP
	varying vec2 vAnisotropyMapUv;
#endif
#ifdef USE_CLEARCOATMAP
	varying vec2 vClearcoatMapUv;
#endif
#ifdef USE_CLEARCOAT_NORMALMAP
	varying vec2 vClearcoatNormalMapUv;
#endif
#ifdef USE_CLEARCOAT_ROUGHNESSMAP
	varying vec2 vClearcoatRoughnessMapUv;
#endif
#ifdef USE_IRIDESCENCEMAP
	varying vec2 vIridescenceMapUv;
#endif
#ifdef USE_IRIDESCENCE_THICKNESSMAP
	varying vec2 vIridescenceThicknessMapUv;
#endif
#ifdef USE_SHEEN_COLORMAP
	varying vec2 vSheenColorMapUv;
#endif
#ifdef USE_SHEEN_ROUGHNESSMAP
	varying vec2 vSheenRoughnessMapUv;
#endif
#ifdef USE_SPECULARMAP
	varying vec2 vSpecularMapUv;
#endif
#ifdef USE_SPECULAR_COLORMAP
	varying vec2 vSpecularColorMapUv;
#endif
#ifdef USE_SPECULAR_INTENSITYMAP
	varying vec2 vSpecularIntensityMapUv;
#endif
#ifdef USE_TRANSMISSIONMAP
	uniform mat3 transmissionMapTransform;
	varying vec2 vTransmissionMapUv;
#endif
#ifdef USE_THICKNESSMAP
	uniform mat3 thicknessMapTransform;
	varying vec2 vThicknessMapUv;
#endif`,uv_pars_vertex:`#if defined( USE_UV ) || defined( USE_ANISOTROPY )
	varying vec2 vUv;
#endif
#ifdef USE_MAP
	uniform mat3 mapTransform;
	varying vec2 vMapUv;
#endif
#ifdef USE_ALPHAMAP
	uniform mat3 alphaMapTransform;
	varying vec2 vAlphaMapUv;
#endif
#ifdef USE_LIGHTMAP
	uniform mat3 lightMapTransform;
	varying vec2 vLightMapUv;
#endif
#ifdef USE_AOMAP
	uniform mat3 aoMapTransform;
	varying vec2 vAoMapUv;
#endif
#ifdef USE_BUMPMAP
	uniform mat3 bumpMapTransform;
	varying vec2 vBumpMapUv;
#endif
#ifdef USE_NORMALMAP
	uniform mat3 normalMapTransform;
	varying vec2 vNormalMapUv;
#endif
#ifdef USE_DISPLACEMENTMAP
	uniform mat3 displacementMapTransform;
	varying vec2 vDisplacementMapUv;
#endif
#ifdef USE_EMISSIVEMAP
	uniform mat3 emissiveMapTransform;
	varying vec2 vEmissiveMapUv;
#endif
#ifdef USE_METALNESSMAP
	uniform mat3 metalnessMapTransform;
	varying vec2 vMetalnessMapUv;
#endif
#ifdef USE_ROUGHNESSMAP
	uniform mat3 roughnessMapTransform;
	varying vec2 vRoughnessMapUv;
#endif
#ifdef USE_DIFFUSE_ROUGHNESSMAP
	uniform mat3 diffuseRoughnessMapTransform;
	varying vec2 vDiffuseRoughnessMapUv;
#endif
#ifdef USE_ANISOTROPYMAP
	uniform mat3 anisotropyMapTransform;
	varying vec2 vAnisotropyMapUv;
#endif
#ifdef USE_CLEARCOATMAP
	uniform mat3 clearcoatMapTransform;
	varying vec2 vClearcoatMapUv;
#endif
#ifdef USE_CLEARCOAT_NORMALMAP
	uniform mat3 clearcoatNormalMapTransform;
	varying vec2 vClearcoatNormalMapUv;
#endif
#ifdef USE_CLEARCOAT_ROUGHNESSMAP
	uniform mat3 clearcoatRoughnessMapTransform;
	varying vec2 vClearcoatRoughnessMapUv;
#endif
#ifdef USE_SHEEN_COLORMAP
	uniform mat3 sheenColorMapTransform;
	varying vec2 vSheenColorMapUv;
#endif
#ifdef USE_SHEEN_ROUGHNESSMAP
	uniform mat3 sheenRoughnessMapTransform;
	varying vec2 vSheenRoughnessMapUv;
#endif
#ifdef USE_IRIDESCENCEMAP
	uniform mat3 iridescenceMapTransform;
	varying vec2 vIridescenceMapUv;
#endif
#ifdef USE_IRIDESCENCE_THICKNESSMAP
	uniform mat3 iridescenceThicknessMapTransform;
	varying vec2 vIridescenceThicknessMapUv;
#endif
#ifdef USE_SPECULARMAP
	uniform mat3 specularMapTransform;
	varying vec2 vSpecularMapUv;
#endif
#ifdef USE_SPECULAR_COLORMAP
	uniform mat3 specularColorMapTransform;
	varying vec2 vSpecularColorMapUv;
#endif
#ifdef USE_SPECULAR_INTENSITYMAP
	uniform mat3 specularIntensityMapTransform;
	varying vec2 vSpecularIntensityMapUv;
#endif
#ifdef USE_TRANSMISSIONMAP
	uniform mat3 transmissionMapTransform;
	varying vec2 vTransmissionMapUv;
#endif
#ifdef USE_THICKNESSMAP
	uniform mat3 thicknessMapTransform;
	varying vec2 vThicknessMapUv;
#endif`,uv_vertex:`#if defined( USE_UV ) || defined( USE_ANISOTROPY )
	vUv = vec3( uv, 1 ).xy;
#endif
#ifdef USE_MAP
	vMapUv = ( mapTransform * vec3( MAP_UV, 1 ) ).xy;
#endif
#ifdef USE_ALPHAMAP
	vAlphaMapUv = ( alphaMapTransform * vec3( ALPHAMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_LIGHTMAP
	vLightMapUv = ( lightMapTransform * vec3( LIGHTMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_AOMAP
	vAoMapUv = ( aoMapTransform * vec3( AOMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_BUMPMAP
	vBumpMapUv = ( bumpMapTransform * vec3( BUMPMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_NORMALMAP
	vNormalMapUv = ( normalMapTransform * vec3( NORMALMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_DISPLACEMENTMAP
	vDisplacementMapUv = ( displacementMapTransform * vec3( DISPLACEMENTMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_EMISSIVEMAP
	vEmissiveMapUv = ( emissiveMapTransform * vec3( EMISSIVEMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_METALNESSMAP
	vMetalnessMapUv = ( metalnessMapTransform * vec3( METALNESSMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_ROUGHNESSMAP
	vRoughnessMapUv = ( roughnessMapTransform * vec3( ROUGHNESSMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_DIFFUSE_ROUGHNESSMAP
	vDiffuseRoughnessMapUv = ( diffuseRoughnessMapTransform * vec3( DIFFUSE_ROUGHNESSMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_ANISOTROPYMAP
	vAnisotropyMapUv = ( anisotropyMapTransform * vec3( ANISOTROPYMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_CLEARCOATMAP
	vClearcoatMapUv = ( clearcoatMapTransform * vec3( CLEARCOATMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_CLEARCOAT_NORMALMAP
	vClearcoatNormalMapUv = ( clearcoatNormalMapTransform * vec3( CLEARCOAT_NORMALMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_CLEARCOAT_ROUGHNESSMAP
	vClearcoatRoughnessMapUv = ( clearcoatRoughnessMapTransform * vec3( CLEARCOAT_ROUGHNESSMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_IRIDESCENCEMAP
	vIridescenceMapUv = ( iridescenceMapTransform * vec3( IRIDESCENCEMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_IRIDESCENCE_THICKNESSMAP
	vIridescenceThicknessMapUv = ( iridescenceThicknessMapTransform * vec3( IRIDESCENCE_THICKNESSMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_SHEEN_COLORMAP
	vSheenColorMapUv = ( sheenColorMapTransform * vec3( SHEEN_COLORMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_SHEEN_ROUGHNESSMAP
	vSheenRoughnessMapUv = ( sheenRoughnessMapTransform * vec3( SHEEN_ROUGHNESSMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_SPECULARMAP
	vSpecularMapUv = ( specularMapTransform * vec3( SPECULARMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_SPECULAR_COLORMAP
	vSpecularColorMapUv = ( specularColorMapTransform * vec3( SPECULAR_COLORMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_SPECULAR_INTENSITYMAP
	vSpecularIntensityMapUv = ( specularIntensityMapTransform * vec3( SPECULAR_INTENSITYMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_TRANSMISSIONMAP
	vTransmissionMapUv = ( transmissionMapTransform * vec3( TRANSMISSIONMAP_UV, 1 ) ).xy;
#endif
#ifdef USE_THICKNESSMAP
	vThicknessMapUv = ( thicknessMapTransform * vec3( THICKNESSMAP_UV, 1 ) ).xy;
#endif`,worldpos_vertex:`#if defined( USE_ENVMAP ) || defined( DISTANCE ) || defined ( USE_SHADOWMAP ) || defined ( USE_TRANSMISSION ) || NUM_SPOT_LIGHT_COORDS > 0
	vec4 worldPosition = vec4( transformed, 1.0 );
	#ifdef USE_BATCHING
		worldPosition = batchingMatrix * worldPosition;
	#endif
	#ifdef USE_INSTANCING
		worldPosition = instanceMatrix * worldPosition;
	#endif
	worldPosition = modelMatrix * worldPosition;
#endif`,background_vert:`varying vec2 vUv;
uniform mat3 uvTransform;
void main() {
	vUv = ( uvTransform * vec3( uv, 1 ) ).xy;
	gl_Position = vec4( position.xy, 1.0, 1.0 );
}`,background_frag:`uniform sampler2D t2D;
uniform float backgroundIntensity;
varying vec2 vUv;
void main() {
	vec4 texColor = texture2D( t2D, vUv );
	#ifdef DECODE_VIDEO_TEXTURE
		texColor = vec4( mix( pow( texColor.rgb * 0.9478672986 + vec3( 0.0521327014 ), vec3( 2.4 ) ), texColor.rgb * 0.0773993808, vec3( lessThanEqual( texColor.rgb, vec3( 0.04045 ) ) ) ), texColor.w );
	#endif
	texColor.rgb *= backgroundIntensity;
	gl_FragColor = texColor;
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
}`,backgroundCube_vert:`varying vec3 vWorldDirection;
#include <common>
void main() {
	vWorldDirection = transformDirection( position, modelMatrix );
	#include <begin_vertex>
	#include <project_vertex>
	gl_Position.z = gl_Position.w;
}`,backgroundCube_frag:`uniform float backgroundBlurriness;
uniform float backgroundIntensity;
uniform mat3 backgroundRotation;
varying vec3 vWorldDirection;
#include <envmap_common_pars_fragment>
#ifndef ENVMAP_TYPE_PMREM
vec3 cubeDirection( int axis, float side, vec2 uv ) {
	vec3 d = vec3( 2.0 * uv - 1.0, side );
	return axis == 0 ? d.zxy : axis == 1 ? d.yzx : d;
}
vec4 sampleBlurred( vec3 direction ) {
	vec3 a = abs( direction );
	int axis = a.x > a.z && a.x > a.y ? 0 : a.z > a.y ? 2 : 1;
	vec3 d = direction / max( max( a.x, a.y ), a.z );
	float side = d[ axis ];
	vec2 uv = 0.5 * ( axis == 0 ? d.yz : axis == 1 ? d.zx : d.xy ) + 0.5;
	float size = float( textureSize( envMap, 0 ).x );
	vec2 p = uv * size - 0.5;
	vec2 i = floor( p );
	vec2 f = p - i;
	vec2 s1 = ( 1.0 + f * ( 3.0 + f * ( 3.0 - 2.0 * f ) ) ) / 6.0;
	vec2 s0 = 1.0 - s1;
	vec2 q = 1.0 - f;
	vec2 t0 = ( i + 0.5 - q * q * q / ( 6.0 * s0 ) ) / size;
	vec2 t1 = ( i + 1.5 + f * f * f / ( 6.0 * s1 ) ) / size;
	return mix(
		mix( textureCube( envMap, cubeDirection( axis, side, t0 ) ), textureCube( envMap, cubeDirection( axis, side, vec2( t1.x, t0.y ) ) ), s1.x ),
		mix( textureCube( envMap, cubeDirection( axis, side, vec2( t0.x, t1.y ) ) ), textureCube( envMap, cubeDirection( axis, side, t1 ) ), s1.x ),
		s1.y
	);
}
#endif
void main() {
	#ifdef ENVMAP_TYPE_PMREM
		vec4 texColor = textureLod( envMap, backgroundRotation * vWorldDirection, roughnessToMip( backgroundBlurriness ) );
	#else
		vec3 direction = backgroundRotation * vWorldDirection;
		vec4 texColor;
		if ( backgroundBlurriness > 0.0 ) {
			texColor = sampleBlurred( direction );
		} else {
			texColor = textureCube( envMap, direction );
		}
	#endif
	texColor.rgb *= backgroundIntensity;
	gl_FragColor = texColor;
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
}`,cube_vert:`varying vec3 vWorldDirection;
#include <common>
void main() {
	vWorldDirection = transformDirection( position, modelMatrix );
	#include <begin_vertex>
	#include <project_vertex>
	gl_Position.z = gl_Position.w;
}`,cube_frag:`uniform samplerCube tCube;
uniform float tFlip;
uniform float opacity;
varying vec3 vWorldDirection;
void main() {
	vec4 texColor = textureCube( tCube, vec3( tFlip * vWorldDirection.x, vWorldDirection.yz ) );
	gl_FragColor = texColor;
	gl_FragColor.a *= opacity;
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
}`,depth_vert:`#include <common>
#include <batching_pars_vertex>
#include <uv_pars_vertex>
#include <displacementmap_pars_vertex>
#include <morphtarget_pars_vertex>
#include <skinning_pars_vertex>
#include <logdepthbuf_pars_vertex>
#include <clipping_planes_pars_vertex>
varying vec2 vHighPrecisionZW;
void main() {
	#include <uv_vertex>
	#include <batching_vertex>
	#include <skinbase_vertex>
	#include <morphinstance_vertex>
	#ifdef USE_DISPLACEMENTMAP
		#include <beginnormal_vertex>
		#include <morphnormal_vertex>
		#include <skinnormal_vertex>
	#endif
	#include <begin_vertex>
	#include <morphtarget_vertex>
	#include <skinning_vertex>
	#include <displacementmap_vertex>
	#include <project_vertex>
	#include <logdepthbuf_vertex>
	#include <clipping_planes_vertex>
	vHighPrecisionZW = gl_Position.zw;
}`,depth_frag:`#if DEPTH_PACKING == 3200
	uniform float opacity;
#endif
#include <common>
#include <packing>
#include <uv_pars_fragment>
#include <map_pars_fragment>
#include <alphamap_pars_fragment>
#include <alphatest_pars_fragment>
#include <alphahash_pars_fragment>
#include <logdepthbuf_pars_fragment>
#include <clipping_planes_pars_fragment>
varying vec2 vHighPrecisionZW;
void main() {
	vec4 diffuseColor = vec4( 1.0 );
	#include <clipping_planes_fragment>
	#if DEPTH_PACKING == 3200
		diffuseColor.a = opacity;
	#endif
	#include <map_fragment>
	#include <alphamap_fragment>
	#include <alphatest_fragment>
	#include <alphahash_fragment>
	#include <logdepthbuf_fragment>
	#ifdef USE_REVERSED_DEPTH_BUFFER
		float fragCoordZ = vHighPrecisionZW[ 0 ] / vHighPrecisionZW[ 1 ];
	#else
		float fragCoordZ = 0.5 * vHighPrecisionZW[ 0 ] / vHighPrecisionZW[ 1 ] + 0.5;
	#endif
	#if DEPTH_PACKING == 3200
		gl_FragColor = vec4( vec3( 1.0 - fragCoordZ ), opacity );
	#elif DEPTH_PACKING == 3201
		gl_FragColor = packDepthToRGBA( fragCoordZ );
	#elif DEPTH_PACKING == 3202
		gl_FragColor = vec4( packDepthToRGB( fragCoordZ ), 1.0 );
	#elif DEPTH_PACKING == 3203
		gl_FragColor = vec4( packDepthToRG( fragCoordZ ), 0.0, 1.0 );
	#endif
}`,distance_vert:`#define DISTANCE
varying vec3 vWorldPosition;
#include <common>
#include <batching_pars_vertex>
#include <uv_pars_vertex>
#include <displacementmap_pars_vertex>
#include <morphtarget_pars_vertex>
#include <skinning_pars_vertex>
#include <clipping_planes_pars_vertex>
void main() {
	#include <uv_vertex>
	#include <batching_vertex>
	#include <skinbase_vertex>
	#include <morphinstance_vertex>
	#ifdef USE_DISPLACEMENTMAP
		#include <beginnormal_vertex>
		#include <morphnormal_vertex>
		#include <skinnormal_vertex>
	#endif
	#include <begin_vertex>
	#include <morphtarget_vertex>
	#include <skinning_vertex>
	#include <displacementmap_vertex>
	#include <project_vertex>
	#include <worldpos_vertex>
	#include <clipping_planes_vertex>
	vWorldPosition = worldPosition.xyz;
}`,distance_frag:`#define DISTANCE
uniform vec3 referencePosition;
uniform float nearDistance;
uniform float farDistance;
varying vec3 vWorldPosition;
#include <common>
#include <uv_pars_fragment>
#include <map_pars_fragment>
#include <alphamap_pars_fragment>
#include <alphatest_pars_fragment>
#include <alphahash_pars_fragment>
#include <clipping_planes_pars_fragment>
void main() {
	vec4 diffuseColor = vec4( 1.0 );
	#include <clipping_planes_fragment>
	#include <map_fragment>
	#include <alphamap_fragment>
	#include <alphatest_fragment>
	#include <alphahash_fragment>
	float dist = length( vWorldPosition - referencePosition );
	dist = ( dist - nearDistance ) / ( farDistance - nearDistance );
	dist = saturate( dist );
	gl_FragColor = vec4( dist, 0.0, 0.0, 1.0 );
}`,equirect_vert:`varying vec3 vWorldDirection;
#include <common>
void main() {
	vWorldDirection = transformDirection( position, modelMatrix );
	#include <begin_vertex>
	#include <project_vertex>
}`,equirect_frag:`uniform sampler2D tEquirect;
varying vec3 vWorldDirection;
#include <common>
void main() {
	vec3 direction = normalize( vWorldDirection );
	vec2 sampleUV = equirectUv( direction );
	gl_FragColor = texture2D( tEquirect, sampleUV );
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
}`,linedashed_vert:`uniform float scale;
attribute float lineDistance;
varying float vLineDistance;
#include <common>
#include <uv_pars_vertex>
#include <color_pars_vertex>
#include <fog_pars_vertex>
#include <morphtarget_pars_vertex>
#include <logdepthbuf_pars_vertex>
#include <clipping_planes_pars_vertex>
void main() {
	vLineDistance = scale * lineDistance;
	#include <uv_vertex>
	#include <color_vertex>
	#include <morphinstance_vertex>
	#include <morphcolor_vertex>
	#include <begin_vertex>
	#include <morphtarget_vertex>
	#include <project_vertex>
	#include <logdepthbuf_vertex>
	#include <clipping_planes_vertex>
	#include <fog_vertex>
}`,linedashed_frag:`uniform vec3 diffuse;
uniform float opacity;
uniform float dashSize;
uniform float totalSize;
varying float vLineDistance;
#include <common>
#include <color_pars_fragment>
#include <uv_pars_fragment>
#include <map_pars_fragment>
#include <fog_pars_fragment>
#include <logdepthbuf_pars_fragment>
#include <clipping_planes_pars_fragment>
void main() {
	vec4 diffuseColor = vec4( diffuse, opacity );
	#include <clipping_planes_fragment>
	if ( mod( vLineDistance, totalSize ) > dashSize ) {
		discard;
	}
	vec3 outgoingLight = vec3( 0.0 );
	#include <logdepthbuf_fragment>
	#include <map_fragment>
	#include <color_fragment>
	outgoingLight = diffuseColor.rgb;
	#include <opaque_fragment>
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
	#include <fog_fragment>
	#include <premultiplied_alpha_fragment>
}`,meshbasic_vert:`#include <common>
#include <batching_pars_vertex>
#include <uv_pars_vertex>
#include <envmap_pars_vertex>
#include <color_pars_vertex>
#include <fog_pars_vertex>
#include <morphtarget_pars_vertex>
#include <skinning_pars_vertex>
#include <logdepthbuf_pars_vertex>
#include <clipping_planes_pars_vertex>
void main() {
	#include <uv_vertex>
	#include <color_vertex>
	#include <morphinstance_vertex>
	#include <morphcolor_vertex>
	#include <batching_vertex>
	#if defined ( USE_ENVMAP ) || defined ( USE_SKINNING )
		#include <beginnormal_vertex>
		#include <morphnormal_vertex>
		#include <skinbase_vertex>
		#include <skinnormal_vertex>
		#include <defaultnormal_vertex>
	#endif
	#include <begin_vertex>
	#include <morphtarget_vertex>
	#include <skinning_vertex>
	#include <project_vertex>
	#include <logdepthbuf_vertex>
	#include <clipping_planes_vertex>
	#include <worldpos_vertex>
	#include <envmap_vertex>
	#include <fog_vertex>
}`,meshbasic_frag:`uniform vec3 diffuse;
uniform float opacity;
#ifndef FLAT_SHADED
	varying vec3 vNormal;
#endif
#include <common>
#include <dithering_pars_fragment>
#include <color_pars_fragment>
#include <uv_pars_fragment>
#include <map_pars_fragment>
#include <alphamap_pars_fragment>
#include <alphatest_pars_fragment>
#include <alphahash_pars_fragment>
#include <aomap_pars_fragment>
#include <lightmap_pars_fragment>
#include <envmap_common_pars_fragment>
#include <envmap_pars_fragment>
#include <fog_pars_fragment>
#include <specularmap_pars_fragment>
#include <logdepthbuf_pars_fragment>
#include <clipping_planes_pars_fragment>
void main() {
	vec4 diffuseColor = vec4( diffuse, opacity );
	#include <clipping_planes_fragment>
	#include <logdepthbuf_fragment>
	#include <map_fragment>
	#include <color_fragment>
	#include <alphamap_fragment>
	#include <alphatest_fragment>
	#include <alphahash_fragment>
	#include <specularmap_fragment>
	ReflectedLight reflectedLight = ReflectedLight( vec3( 0.0 ), vec3( 0.0 ), vec3( 0.0 ), vec3( 0.0 ) );
	#ifdef USE_LIGHTMAP
		vec4 lightMapTexel = texture2D( lightMap, vLightMapUv );
		reflectedLight.indirectDiffuse += lightMapTexel.rgb * lightMapIntensity * RECIPROCAL_PI;
	#else
		reflectedLight.indirectDiffuse += vec3( 1.0 );
	#endif
	#include <aomap_fragment>
	reflectedLight.indirectDiffuse *= diffuseColor.rgb;
	vec3 outgoingLight = reflectedLight.indirectDiffuse;
	#include <envmap_fragment>
	#include <opaque_fragment>
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
	#include <fog_fragment>
	#include <premultiplied_alpha_fragment>
	#include <dithering_fragment>
}`,meshlambert_vert:`#define LAMBERT
varying vec3 vViewPosition;
#include <common>
#include <batching_pars_vertex>
#include <uv_pars_vertex>
#include <displacementmap_pars_vertex>
#include <envmap_pars_vertex>
#include <color_pars_vertex>
#include <fog_pars_vertex>
#include <normal_pars_vertex>
#include <morphtarget_pars_vertex>
#include <skinning_pars_vertex>
#include <shadowmap_pars_vertex>
#include <logdepthbuf_pars_vertex>
#include <clipping_planes_pars_vertex>
void main() {
	#include <uv_vertex>
	#include <color_vertex>
	#include <morphinstance_vertex>
	#include <morphcolor_vertex>
	#include <batching_vertex>
	#include <beginnormal_vertex>
	#include <morphnormal_vertex>
	#include <skinbase_vertex>
	#include <skinnormal_vertex>
	#include <defaultnormal_vertex>
	#include <normal_vertex>
	#include <begin_vertex>
	#include <morphtarget_vertex>
	#include <skinning_vertex>
	#include <displacementmap_vertex>
	#include <project_vertex>
	#include <logdepthbuf_vertex>
	#include <clipping_planes_vertex>
	vViewPosition = - mvPosition.xyz;
	#include <worldpos_vertex>
	#include <envmap_vertex>
	#include <shadowmap_vertex>
	#include <fog_vertex>
}`,meshlambert_frag:`#define LAMBERT
uniform vec3 diffuse;
uniform vec3 emissive;
uniform float opacity;
#include <common>
#include <dithering_pars_fragment>
#include <color_pars_fragment>
#include <uv_pars_fragment>
#include <map_pars_fragment>
#include <alphamap_pars_fragment>
#include <alphatest_pars_fragment>
#include <alphahash_pars_fragment>
#include <aomap_pars_fragment>
#include <lightmap_pars_fragment>
#include <emissivemap_pars_fragment>
#include <envmap_common_pars_fragment>
#include <envmap_pars_fragment>
#include <envmap_physical_pars_fragment>
#include <fog_pars_fragment>
#include <bsdfs>
#include <lights_pars_begin>
#include <normal_pars_fragment>
#include <lights_lambert_pars_fragment>
#include <shadowmap_pars_fragment>
#include <bumpmap_pars_fragment>
#include <normalmap_pars_fragment>
#include <specularmap_pars_fragment>
#include <logdepthbuf_pars_fragment>
#include <clipping_planes_pars_fragment>
void main() {
	vec4 diffuseColor = vec4( diffuse, opacity );
	#include <clipping_planes_fragment>
	ReflectedLight reflectedLight = ReflectedLight( vec3( 0.0 ), vec3( 0.0 ), vec3( 0.0 ), vec3( 0.0 ) );
	vec3 totalEmissiveRadiance = emissive;
	#include <logdepthbuf_fragment>
	#include <map_fragment>
	#include <color_fragment>
	#include <alphamap_fragment>
	#include <alphatest_fragment>
	#include <alphahash_fragment>
	#include <specularmap_fragment>
	#include <normal_fragment_begin>
	#include <normal_fragment_maps>
	#include <emissivemap_fragment>
	#include <lights_lambert_fragment>
	#include <lights_fragment_begin>
	#include <lights_fragment_maps>
	#include <lights_fragment_end>
	#include <aomap_fragment>
	vec3 outgoingLight = reflectedLight.directDiffuse + reflectedLight.indirectDiffuse + totalEmissiveRadiance;
	#include <envmap_fragment>
	#include <opaque_fragment>
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
	#include <fog_fragment>
	#include <premultiplied_alpha_fragment>
	#include <dithering_fragment>
}`,meshmatcap_vert:`#define MATCAP
varying vec3 vViewPosition;
#include <common>
#include <batching_pars_vertex>
#include <uv_pars_vertex>
#include <color_pars_vertex>
#include <displacementmap_pars_vertex>
#include <fog_pars_vertex>
#include <normal_pars_vertex>
#include <morphtarget_pars_vertex>
#include <skinning_pars_vertex>
#include <logdepthbuf_pars_vertex>
#include <clipping_planes_pars_vertex>
void main() {
	#include <uv_vertex>
	#include <color_vertex>
	#include <morphinstance_vertex>
	#include <morphcolor_vertex>
	#include <batching_vertex>
	#include <beginnormal_vertex>
	#include <morphnormal_vertex>
	#include <skinbase_vertex>
	#include <skinnormal_vertex>
	#include <defaultnormal_vertex>
	#include <normal_vertex>
	#include <begin_vertex>
	#include <morphtarget_vertex>
	#include <skinning_vertex>
	#include <displacementmap_vertex>
	#include <project_vertex>
	#include <logdepthbuf_vertex>
	#include <clipping_planes_vertex>
	#include <fog_vertex>
	vViewPosition = - mvPosition.xyz;
}`,meshmatcap_frag:`#define MATCAP
uniform vec3 diffuse;
uniform float opacity;
uniform sampler2D matcap;
varying vec3 vViewPosition;
#include <common>
#include <dithering_pars_fragment>
#include <color_pars_fragment>
#include <uv_pars_fragment>
#include <map_pars_fragment>
#include <alphamap_pars_fragment>
#include <alphatest_pars_fragment>
#include <alphahash_pars_fragment>
#include <fog_pars_fragment>
#include <normal_pars_fragment>
#include <bumpmap_pars_fragment>
#include <normalmap_pars_fragment>
#include <logdepthbuf_pars_fragment>
#include <clipping_planes_pars_fragment>
void main() {
	vec4 diffuseColor = vec4( diffuse, opacity );
	#include <clipping_planes_fragment>
	#include <logdepthbuf_fragment>
	#include <map_fragment>
	#include <color_fragment>
	#include <alphamap_fragment>
	#include <alphatest_fragment>
	#include <alphahash_fragment>
	#include <normal_fragment_begin>
	#include <normal_fragment_maps>
	vec3 viewDir = normalize( vViewPosition );
	vec3 x = normalize( vec3( viewDir.z, 0.0, - viewDir.x ) );
	vec3 y = cross( viewDir, x );
	vec2 uv = vec2( dot( x, normal ), dot( y, normal ) ) * 0.495 + 0.5;
	#ifdef USE_MATCAP
		vec4 matcapColor = texture2D( matcap, uv );
	#else
		vec4 matcapColor = vec4( vec3( mix( 0.2, 0.8, uv.y ) ), 1.0 );
	#endif
	vec3 outgoingLight = diffuseColor.rgb * matcapColor.rgb;
	#include <opaque_fragment>
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
	#include <fog_fragment>
	#include <premultiplied_alpha_fragment>
	#include <dithering_fragment>
}`,meshnormal_vert:`#define NORMAL
#if defined( FLAT_SHADED ) || defined( USE_BUMPMAP ) || defined( USE_NORMALMAP_TANGENTSPACE )
	varying vec3 vViewPosition;
#endif
#include <common>
#include <batching_pars_vertex>
#include <uv_pars_vertex>
#include <displacementmap_pars_vertex>
#include <normal_pars_vertex>
#include <morphtarget_pars_vertex>
#include <skinning_pars_vertex>
#include <logdepthbuf_pars_vertex>
#include <clipping_planes_pars_vertex>
void main() {
	#include <uv_vertex>
	#include <batching_vertex>
	#include <beginnormal_vertex>
	#include <morphinstance_vertex>
	#include <morphnormal_vertex>
	#include <skinbase_vertex>
	#include <skinnormal_vertex>
	#include <defaultnormal_vertex>
	#include <normal_vertex>
	#include <begin_vertex>
	#include <morphtarget_vertex>
	#include <skinning_vertex>
	#include <displacementmap_vertex>
	#include <project_vertex>
	#include <logdepthbuf_vertex>
	#include <clipping_planes_vertex>
#if defined( FLAT_SHADED ) || defined( USE_BUMPMAP ) || defined( USE_NORMALMAP_TANGENTSPACE )
	vViewPosition = - mvPosition.xyz;
#endif
}`,meshnormal_frag:`#define NORMAL
uniform float opacity;
#if defined( FLAT_SHADED ) || defined( USE_BUMPMAP ) || defined( USE_NORMALMAP_TANGENTSPACE )
	varying vec3 vViewPosition;
#endif
#include <uv_pars_fragment>
#include <normal_pars_fragment>
#include <bumpmap_pars_fragment>
#include <normalmap_pars_fragment>
#include <logdepthbuf_pars_fragment>
#include <clipping_planes_pars_fragment>
void main() {
	vec4 diffuseColor = vec4( 0.0, 0.0, 0.0, opacity );
	#include <clipping_planes_fragment>
	#include <logdepthbuf_fragment>
	#include <normal_fragment_begin>
	#include <normal_fragment_maps>
	gl_FragColor = vec4( normalize( normal ) * 0.5 + 0.5, diffuseColor.a );
	#ifdef OPAQUE
		gl_FragColor.a = 1.0;
	#endif
}`,meshphong_vert:`#define PHONG
varying vec3 vViewPosition;
#include <common>
#include <batching_pars_vertex>
#include <uv_pars_vertex>
#include <displacementmap_pars_vertex>
#include <envmap_pars_vertex>
#include <color_pars_vertex>
#include <fog_pars_vertex>
#include <normal_pars_vertex>
#include <morphtarget_pars_vertex>
#include <skinning_pars_vertex>
#include <shadowmap_pars_vertex>
#include <logdepthbuf_pars_vertex>
#include <clipping_planes_pars_vertex>
void main() {
	#include <uv_vertex>
	#include <color_vertex>
	#include <morphcolor_vertex>
	#include <batching_vertex>
	#include <beginnormal_vertex>
	#include <morphinstance_vertex>
	#include <morphnormal_vertex>
	#include <skinbase_vertex>
	#include <skinnormal_vertex>
	#include <defaultnormal_vertex>
	#include <normal_vertex>
	#include <begin_vertex>
	#include <morphtarget_vertex>
	#include <skinning_vertex>
	#include <displacementmap_vertex>
	#include <project_vertex>
	#include <logdepthbuf_vertex>
	#include <clipping_planes_vertex>
	vViewPosition = - mvPosition.xyz;
	#include <worldpos_vertex>
	#include <envmap_vertex>
	#include <shadowmap_vertex>
	#include <fog_vertex>
}`,meshphong_frag:`#define PHONG
uniform vec3 diffuse;
uniform vec3 emissive;
uniform vec3 specular;
uniform float shininess;
uniform float opacity;
#include <common>
#include <dithering_pars_fragment>
#include <color_pars_fragment>
#include <uv_pars_fragment>
#include <map_pars_fragment>
#include <alphamap_pars_fragment>
#include <alphatest_pars_fragment>
#include <alphahash_pars_fragment>
#include <aomap_pars_fragment>
#include <lightmap_pars_fragment>
#include <emissivemap_pars_fragment>
#include <envmap_common_pars_fragment>
#include <envmap_pars_fragment>
#include <envmap_physical_pars_fragment>
#include <fog_pars_fragment>
#include <bsdfs>
#include <lights_pars_begin>
#include <normal_pars_fragment>
#include <lights_phong_pars_fragment>
#include <shadowmap_pars_fragment>
#include <bumpmap_pars_fragment>
#include <normalmap_pars_fragment>
#include <specularmap_pars_fragment>
#include <logdepthbuf_pars_fragment>
#include <clipping_planes_pars_fragment>
void main() {
	vec4 diffuseColor = vec4( diffuse, opacity );
	#include <clipping_planes_fragment>
	ReflectedLight reflectedLight = ReflectedLight( vec3( 0.0 ), vec3( 0.0 ), vec3( 0.0 ), vec3( 0.0 ) );
	vec3 totalEmissiveRadiance = emissive;
	#include <logdepthbuf_fragment>
	#include <map_fragment>
	#include <color_fragment>
	#include <alphamap_fragment>
	#include <alphatest_fragment>
	#include <alphahash_fragment>
	#include <specularmap_fragment>
	#include <normal_fragment_begin>
	#include <normal_fragment_maps>
	#include <emissivemap_fragment>
	#include <lights_phong_fragment>
	#include <lights_fragment_begin>
	#include <lights_fragment_maps>
	#include <lights_fragment_end>
	#include <aomap_fragment>
	vec3 outgoingLight = reflectedLight.directDiffuse + reflectedLight.indirectDiffuse + reflectedLight.directSpecular + reflectedLight.indirectSpecular + totalEmissiveRadiance;
	#include <envmap_fragment>
	#include <opaque_fragment>
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
	#include <fog_fragment>
	#include <premultiplied_alpha_fragment>
	#include <dithering_fragment>
}`,meshphysical_vert:`#define STANDARD
varying vec3 vViewPosition;
#ifdef USE_TRANSMISSION
	varying vec3 vWorldPosition;
#endif
#include <common>
#include <batching_pars_vertex>
#include <uv_pars_vertex>
#include <displacementmap_pars_vertex>
#include <color_pars_vertex>
#include <fog_pars_vertex>
#include <normal_pars_vertex>
#include <morphtarget_pars_vertex>
#include <skinning_pars_vertex>
#include <shadowmap_pars_vertex>
#include <logdepthbuf_pars_vertex>
#include <clipping_planes_pars_vertex>
void main() {
	#include <uv_vertex>
	#include <color_vertex>
	#include <morphinstance_vertex>
	#include <morphcolor_vertex>
	#include <batching_vertex>
	#include <beginnormal_vertex>
	#include <morphnormal_vertex>
	#include <skinbase_vertex>
	#include <skinnormal_vertex>
	#include <defaultnormal_vertex>
	#include <normal_vertex>
	#include <begin_vertex>
	#include <morphtarget_vertex>
	#include <skinning_vertex>
	#include <displacementmap_vertex>
	#include <project_vertex>
	#include <logdepthbuf_vertex>
	#include <clipping_planes_vertex>
	vViewPosition = - mvPosition.xyz;
	#include <worldpos_vertex>
	#include <shadowmap_vertex>
	#include <fog_vertex>
#ifdef USE_TRANSMISSION
	vWorldPosition = worldPosition.xyz;
#endif
}`,meshphysical_frag:`#define STANDARD
#ifdef PHYSICAL
	#define IOR
	#define USE_SPECULAR
#endif
uniform vec3 diffuse;
uniform vec3 emissive;
uniform float roughness;
uniform float metalness;
uniform float opacity;
#ifdef IOR
	uniform float ior;
#endif
#ifdef USE_SPECULAR
	uniform float specularIntensity;
	uniform vec3 specularColor;
	#ifdef USE_SPECULAR_COLORMAP
		uniform sampler2D specularColorMap;
	#endif
	#ifdef USE_SPECULAR_INTENSITYMAP
		uniform sampler2D specularIntensityMap;
	#endif
#endif
#ifdef USE_CLEARCOAT
	uniform float clearcoat;
	uniform float clearcoatRoughness;
#endif
#ifdef USE_DIFFUSE_ROUGHNESS
	uniform float diffuseRoughness;
	#ifdef USE_DIFFUSE_ROUGHNESSMAP
		uniform sampler2D diffuseRoughnessMap;
	#endif
#endif
#ifdef USE_DISPERSION
	uniform float dispersion;
#endif
#ifdef USE_RETROREFLECTION
	uniform float retroreflectivity;
#endif
#ifdef USE_IRIDESCENCE
	uniform float iridescence;
	uniform float iridescenceIOR;
	uniform float iridescenceThicknessMinimum;
	uniform float iridescenceThicknessMaximum;
#endif
#ifdef USE_SHEEN
	uniform vec3 sheenColor;
	uniform float sheenRoughness;
	#ifdef USE_SHEEN_COLORMAP
		uniform sampler2D sheenColorMap;
	#endif
	#ifdef USE_SHEEN_ROUGHNESSMAP
		uniform sampler2D sheenRoughnessMap;
	#endif
#endif
#ifdef USE_ANISOTROPY
	uniform vec2 anisotropyVector;
	#ifdef USE_ANISOTROPYMAP
		uniform sampler2D anisotropyMap;
	#endif
#endif
varying vec3 vViewPosition;
#include <common>
#include <dithering_pars_fragment>
#include <color_pars_fragment>
#include <uv_pars_fragment>
#include <map_pars_fragment>
#include <alphamap_pars_fragment>
#include <alphatest_pars_fragment>
#include <alphahash_pars_fragment>
#include <aomap_pars_fragment>
#include <lightmap_pars_fragment>
#include <emissivemap_pars_fragment>
#include <iridescence_fragment>
#include <envmap_common_pars_fragment>
#include <envmap_physical_pars_fragment>
#include <fog_pars_fragment>
#include <lights_pars_begin>
#include <normal_pars_fragment>
#include <lights_physical_pars_fragment>
#include <transmission_pars_fragment>
#include <shadowmap_pars_fragment>
#include <bumpmap_pars_fragment>
#include <normalmap_pars_fragment>
#include <clearcoat_pars_fragment>
#include <iridescence_pars_fragment>
#include <roughnessmap_pars_fragment>
#include <metalnessmap_pars_fragment>
#include <logdepthbuf_pars_fragment>
#include <clipping_planes_pars_fragment>
void main() {
	vec4 diffuseColor = vec4( diffuse, opacity );
	#include <clipping_planes_fragment>
	ReflectedLight reflectedLight = ReflectedLight( vec3( 0.0 ), vec3( 0.0 ), vec3( 0.0 ), vec3( 0.0 ) );
	vec3 totalEmissiveRadiance = emissive;
	#include <logdepthbuf_fragment>
	#include <map_fragment>
	#include <color_fragment>
	#include <alphamap_fragment>
	#include <alphatest_fragment>
	#include <alphahash_fragment>
	#include <roughnessmap_fragment>
	#include <metalnessmap_fragment>
	#include <normal_fragment_begin>
	#include <normal_fragment_maps>
	#include <clearcoat_normal_fragment_begin>
	#include <clearcoat_normal_fragment_maps>
	#include <emissivemap_fragment>
	#include <lights_physical_fragment>
	#include <lights_fragment_begin>
	#include <lights_fragment_maps>
	#include <lights_fragment_end>
	#include <aomap_fragment>
	vec3 totalDiffuse = reflectedLight.directDiffuse + reflectedLight.indirectDiffuse;
	vec3 totalSpecular = reflectedLight.directSpecular + reflectedLight.indirectSpecular;
	#include <transmission_fragment>
	vec3 outgoingLight = totalDiffuse + totalSpecular + totalEmissiveRadiance;
	#ifdef USE_SHEEN
 
		outgoingLight = outgoingLight + sheenSpecularDirect + sheenSpecularIndirect;
 
 	#endif
	#ifdef USE_CLEARCOAT
		float dotNVcc = saturate( dot( geometryClearcoatNormal, geometryViewDir ) );
		vec3 Fcc = F_Schlick( material.clearcoatF0, material.clearcoatF90, dotNVcc );
		outgoingLight = outgoingLight * ( 1.0 - material.clearcoat * Fcc ) + ( clearcoatSpecularDirect + clearcoatSpecularIndirect ) * material.clearcoat;
	#endif
	#include <opaque_fragment>
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
	#include <fog_fragment>
	#include <premultiplied_alpha_fragment>
	#include <dithering_fragment>
}`,meshtoon_vert:`#define TOON
varying vec3 vViewPosition;
#include <common>
#include <batching_pars_vertex>
#include <uv_pars_vertex>
#include <displacementmap_pars_vertex>
#include <color_pars_vertex>
#include <fog_pars_vertex>
#include <normal_pars_vertex>
#include <morphtarget_pars_vertex>
#include <skinning_pars_vertex>
#include <shadowmap_pars_vertex>
#include <logdepthbuf_pars_vertex>
#include <clipping_planes_pars_vertex>
void main() {
	#include <uv_vertex>
	#include <color_vertex>
	#include <morphinstance_vertex>
	#include <morphcolor_vertex>
	#include <batching_vertex>
	#include <beginnormal_vertex>
	#include <morphnormal_vertex>
	#include <skinbase_vertex>
	#include <skinnormal_vertex>
	#include <defaultnormal_vertex>
	#include <normal_vertex>
	#include <begin_vertex>
	#include <morphtarget_vertex>
	#include <skinning_vertex>
	#include <displacementmap_vertex>
	#include <project_vertex>
	#include <logdepthbuf_vertex>
	#include <clipping_planes_vertex>
	vViewPosition = - mvPosition.xyz;
	#include <worldpos_vertex>
	#include <shadowmap_vertex>
	#include <fog_vertex>
}`,meshtoon_frag:`#define TOON
uniform vec3 diffuse;
uniform vec3 emissive;
uniform float opacity;
#include <common>
#include <dithering_pars_fragment>
#include <color_pars_fragment>
#include <uv_pars_fragment>
#include <map_pars_fragment>
#include <alphamap_pars_fragment>
#include <alphatest_pars_fragment>
#include <alphahash_pars_fragment>
#include <aomap_pars_fragment>
#include <lightmap_pars_fragment>
#include <emissivemap_pars_fragment>
#include <gradientmap_pars_fragment>
#include <fog_pars_fragment>
#include <bsdfs>
#include <lights_pars_begin>
#include <normal_pars_fragment>
#include <lights_toon_pars_fragment>
#include <shadowmap_pars_fragment>
#include <bumpmap_pars_fragment>
#include <normalmap_pars_fragment>
#include <logdepthbuf_pars_fragment>
#include <clipping_planes_pars_fragment>
void main() {
	vec4 diffuseColor = vec4( diffuse, opacity );
	#include <clipping_planes_fragment>
	ReflectedLight reflectedLight = ReflectedLight( vec3( 0.0 ), vec3( 0.0 ), vec3( 0.0 ), vec3( 0.0 ) );
	vec3 totalEmissiveRadiance = emissive;
	#include <logdepthbuf_fragment>
	#include <map_fragment>
	#include <color_fragment>
	#include <alphamap_fragment>
	#include <alphatest_fragment>
	#include <alphahash_fragment>
	#include <normal_fragment_begin>
	#include <normal_fragment_maps>
	#include <emissivemap_fragment>
	#include <lights_toon_fragment>
	#include <lights_fragment_begin>
	#include <lights_fragment_maps>
	#include <lights_fragment_end>
	#include <aomap_fragment>
	vec3 outgoingLight = reflectedLight.directDiffuse + reflectedLight.indirectDiffuse + totalEmissiveRadiance;
	#include <opaque_fragment>
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
	#include <fog_fragment>
	#include <premultiplied_alpha_fragment>
	#include <dithering_fragment>
}`,points_vert:`uniform float size;
uniform float scale;
#include <common>
#include <color_pars_vertex>
#include <fog_pars_vertex>
#include <morphtarget_pars_vertex>
#include <logdepthbuf_pars_vertex>
#include <clipping_planes_pars_vertex>
#ifdef USE_POINTS_UV
	varying vec2 vUv;
	uniform mat3 uvTransform;
#endif
void main() {
	#ifdef USE_POINTS_UV
		vUv = ( uvTransform * vec3( uv, 1 ) ).xy;
	#endif
	#include <color_vertex>
	#include <morphinstance_vertex>
	#include <morphcolor_vertex>
	#include <begin_vertex>
	#include <morphtarget_vertex>
	#include <project_vertex>
	gl_PointSize = size;
	#ifdef USE_SIZEATTENUATION
		bool isPerspective = isPerspectiveMatrix( projectionMatrix );
		if ( isPerspective ) gl_PointSize *= ( scale / - mvPosition.z );
	#endif
	#include <logdepthbuf_vertex>
	#include <clipping_planes_vertex>
	#include <worldpos_vertex>
	#include <fog_vertex>
}`,points_frag:`uniform vec3 diffuse;
uniform float opacity;
#include <common>
#include <color_pars_fragment>
#include <map_particle_pars_fragment>
#include <alphatest_pars_fragment>
#include <alphahash_pars_fragment>
#include <fog_pars_fragment>
#include <logdepthbuf_pars_fragment>
#include <clipping_planes_pars_fragment>
void main() {
	vec4 diffuseColor = vec4( diffuse, opacity );
	#include <clipping_planes_fragment>
	vec3 outgoingLight = vec3( 0.0 );
	#include <logdepthbuf_fragment>
	#include <map_particle_fragment>
	#include <color_fragment>
	#include <alphatest_fragment>
	#include <alphahash_fragment>
	outgoingLight = diffuseColor.rgb;
	#include <opaque_fragment>
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
	#include <fog_fragment>
	#include <premultiplied_alpha_fragment>
}`,shadow_vert:`#include <common>
#include <batching_pars_vertex>
#include <fog_pars_vertex>
#include <morphtarget_pars_vertex>
#include <skinning_pars_vertex>
#include <logdepthbuf_pars_vertex>
#include <shadowmap_pars_vertex>
void main() {
	#include <batching_vertex>
	#include <beginnormal_vertex>
	#include <morphinstance_vertex>
	#include <morphnormal_vertex>
	#include <skinbase_vertex>
	#include <skinnormal_vertex>
	#include <defaultnormal_vertex>
	#include <begin_vertex>
	#include <morphtarget_vertex>
	#include <skinning_vertex>
	#include <project_vertex>
	#include <logdepthbuf_vertex>
	#include <worldpos_vertex>
	#include <shadowmap_vertex>
	#include <fog_vertex>
}`,shadow_frag:`uniform vec3 color;
uniform float opacity;
#include <common>
#include <fog_pars_fragment>
#include <bsdfs>
#include <lights_pars_begin>
#include <logdepthbuf_pars_fragment>
#include <shadowmap_pars_fragment>
#include <shadowmask_pars_fragment>
void main() {
	#include <logdepthbuf_fragment>
	gl_FragColor = vec4( color, opacity * ( 1.0 - getShadowMask() ) );
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
	#include <fog_fragment>
	#include <premultiplied_alpha_fragment>
}`,sprite_vert:`uniform float rotation;
uniform vec2 center;
#include <common>
#include <uv_pars_vertex>
#include <fog_pars_vertex>
#include <logdepthbuf_pars_vertex>
#include <clipping_planes_pars_vertex>
void main() {
	#include <uv_vertex>
	vec4 mvPosition = modelViewMatrix[ 3 ];
	vec2 scale = vec2( length( modelMatrix[ 0 ].xyz ), length( modelMatrix[ 1 ].xyz ) );
	#ifndef USE_SIZEATTENUATION
		bool isPerspective = isPerspectiveMatrix( projectionMatrix );
		if ( isPerspective ) scale *= - mvPosition.z;
	#endif
	vec2 alignedPosition = ( position.xy - ( center - vec2( 0.5 ) ) ) * scale;
	vec2 rotatedPosition;
	rotatedPosition.x = cos( rotation ) * alignedPosition.x - sin( rotation ) * alignedPosition.y;
	rotatedPosition.y = sin( rotation ) * alignedPosition.x + cos( rotation ) * alignedPosition.y;
	mvPosition.xy += rotatedPosition;
	gl_Position = projectionMatrix * mvPosition;
	#include <logdepthbuf_vertex>
	#include <clipping_planes_vertex>
	#include <fog_vertex>
}`,sprite_frag:`uniform vec3 diffuse;
uniform float opacity;
#include <common>
#include <uv_pars_fragment>
#include <map_pars_fragment>
#include <alphamap_pars_fragment>
#include <alphatest_pars_fragment>
#include <alphahash_pars_fragment>
#include <fog_pars_fragment>
#include <logdepthbuf_pars_fragment>
#include <clipping_planes_pars_fragment>
void main() {
	vec4 diffuseColor = vec4( diffuse, opacity );
	#include <clipping_planes_fragment>
	vec3 outgoingLight = vec3( 0.0 );
	#include <logdepthbuf_fragment>
	#include <map_fragment>
	#include <alphamap_fragment>
	#include <alphatest_fragment>
	#include <alphahash_fragment>
	outgoingLight = diffuseColor.rgb;
	#include <opaque_fragment>
	#include <tonemapping_fragment>
	#include <colorspace_fragment>
	#include <fog_fragment>
}`},af=class extends Ci{constructor(e=1,t={}){super(e,e,t),this.isWebGLCubeRenderTarget=!0;let n={width:e,height:e,depth:1},r=[n,n,n,n,n,n];this.texture=new xl(r),this._setTextureOptions(t),this.texture.isRenderTargetTexture=!0}fromEquirectangularTexture(e,t){this.texture.type=t.type,this.texture.colorSpace=t.colorSpace,this.texture.generateMipmaps=t.generateMipmaps,this.texture.minFilter=t.minFilter,this.texture.magFilter=t.magFilter;let n={uniforms:{tEquirect:{value:null}},vertexShader:`

				varying vec3 vWorldDirection;

				vec3 transformDirection( in vec3 dir, in mat4 matrix ) {

					return normalize( ( matrix * vec4( dir, 0.0 ) ).xyz );

				}

				void main() {

					vWorldDirection = transformDirection( position, modelMatrix );

					#include <begin_vertex>
					#include <project_vertex>

				}
			`,fragmentShader:`

				uniform sampler2D tEquirect;

				varying vec3 vWorldDirection;

				#include <common>

				void main() {

					vec3 direction = normalize( vWorldDirection );

					vec2 sampleUV = equirectUv( direction );

					gl_FragColor = texture2D( tEquirect, sampleUV );

				}
			`},r=new Tl(5,5,5),i=new su({name:`CubemapFromEquirect`,uniforms:eu(n.uniforms),vertexShader:n.vertexShader,fragmentShader:n.fragmentShader,side:1,blending:0});i.uniforms.tEquirect.value=t;let a=new dl(r,i),o=t.minFilter;return t.minFilter===1008&&(t.minFilter=Se),new gd(1,10,this).update(e,a),t.minFilter=o,a.geometry.dispose(),a.material.dispose(),this}clear(e,t=!0,n=!0,r=!0){let i=e.getRenderTarget();for(let i=0;i<6;i++)e.setRenderTarget(this,i),e.clear(t,n,r);e.setRenderTarget(i)}},of=class{constructor(e,t){this._renderer=e,this._name=t,this._cubeCamera=new gd(1,10,null),this._boxMesh=new dl(new Tl(5,5,5),null),this._cubemapMaterial=null,this._equirectMaterial=null}fromTexture(e,t){let n;return e.mapping===301||e.mapping===302?(this._cubemapMaterial===null&&(this._cubemapMaterial=uf(this._name)),n=this._cubemapMaterial,n.uniforms.flipEnvMap.value=e.isRenderTargetTexture===!1?-1:1):(this._equirectMaterial===null&&(this._equirectMaterial=lf(this._name)),n=this._equirectMaterial),n.uniforms.envMap.value=e,this.render(t,0,n),t}render(e,t,n){let r=this._boxMesh,i=this._cubeCamera;r.material=n,i.renderTarget=e,i.activeMipmapLevel=t;let a=e.width>>t;e.viewport.set(0,0,a,a),i.update(this._renderer,r),e.viewport.set(0,0,e.width,e.height)}compileCubemapShader(){this._cubemapMaterial===null&&(this._cubemapMaterial=uf(this._name),this._compileMaterial(this._cubemapMaterial))}compileEquirectangularShader(){this._equirectMaterial===null&&(this._equirectMaterial=lf(this._name),this._compileMaterial(this._equirectMaterial))}dispose(){this._cubemapMaterial!==null&&this._cubemapMaterial.dispose(),this._equirectMaterial!==null&&this._equirectMaterial.dispose(),this._boxMesh.geometry.dispose()}_compileMaterial(e){this._boxMesh.material=e,this._renderer.compile(this._boxMesh,this._cubeCamera.children[0])}};function sf(e,t,n){return new af(e,{minFilter:we,generateMipmaps:t,type:it,colorSpace:ur,depthBuffer:n})}function cf(e,t,n){return new su({name:e,uniforms:t,vertexShader:X.cube_vert,fragmentShader:n,side:1,blending:0,depthTest:!1,depthWrite:!1})}function lf(e){return cf(e+`EquirectangularToCubemap`,{envMap:{value:null}},`

		varying vec3 vWorldDirection;

		uniform sampler2D envMap;

		#include <common>

		void main() {

			// Average four subpixel samples to preserve small, bright features.
			vec3 direction = normalize( vWorldDirection );
			vec3 dx = dFdx( direction ) * 0.25;
			vec3 dy = dFdy( direction ) * 0.25;

			vec3 color = textureLod( envMap, equirectUv( normalize( direction - dx - dy ) ), 0.0 ).rgb;
			color += textureLod( envMap, equirectUv( normalize( direction + dx - dy ) ), 0.0 ).rgb;
			color += textureLod( envMap, equirectUv( normalize( direction - dx + dy ) ), 0.0 ).rgb;
			color += textureLod( envMap, equirectUv( normalize( direction + dx + dy ) ), 0.0 ).rgb;
			gl_FragColor = vec4( color * 0.25, 1.0 );

		}
	`)}function uf(e){return cf(e+`CubemapToCubemap`,{envMap:{value:null},flipEnvMap:{value:-1}},`

		varying vec3 vWorldDirection;

		uniform samplerCube envMap;
		uniform float flipEnvMap;

		void main() {

			gl_FragColor = vec4( textureLod( envMap, vec3( flipEnvMap * vWorldDirection.x, vWorldDirection.yz ), 0.0 ).rgb, 1.0 );

		}
	`)}var df=256,ff=256,pf=512,mf=class{constructor(e){this._cubeMapGenerator=new of(e,`BackgroundBlur`),this._sourceTarget=null,this._blurMaterial=null}fromTexture(e,t,n=null){let r=t*9-1,i=(r<0?Math.max(r+1,0):2**r)/64,a=Math.min(Math.max(ri(6/i),16),df),o=Math.min(2*a,ff),s=2/o,c=2/a,l=Math.max(Math.sqrt(Math.max(i*i-c*c/3-s*s/6,0)),.25*c);n!==null&&n.width!==a&&(n.dispose(),n=null),n===null&&(n=sf(a,!1,!1),n.texture.minFilter=Se);let u=this._getSourceTarget(e);this._blurMaterial===null&&(this._blurMaterial=cf(`BackgroundBlur`,{envMap:{value:null},falloff:{value:0},level:{value:0},sourceSize:{value:0},radius:{value:0}},`

		#include <common>

		uniform samplerCube envMap;
		uniform float falloff;
		uniform float level;
		uniform int sourceSize;
		uniform int radius;

		varying vec3 vWorldDirection;

		// The texels of a cube map get smaller towards the edges of a face.
		// Taps read a coarser level there, so that they do not skip texels.
		vec3 sampleSource( vec3 tap ) {

			vec3 a = abs( tap );

			float m = max( a.x, max( a.y, a.z ) );

			return textureLod( envMap, tap, m < 1.0 ? level - 2.0 * log2( m ) : level ).rgb;

		}

		void main() {

			vec3 direction = normalize( vWorldDirection );
			float spacing = 2.0 / float( sourceSize );
			vec3 color = vec3( 0.0 );
			float weightSum = 0.0;

			if ( radius > 0 ) {

				vec3 up = abs( direction.z ) < 0.999 ? vec3( 0.0, 0.0, 1.0 ) : vec3( 1.0, 0.0, 0.0 );
				vec3 tangent = normalize( cross( up, direction ) );
				vec3 bitangent = cross( direction, tangent );

				// Weight tangent-plane taps by angular Gaussian and solid angle.
				// Uniform bounds prevent loop unrolling.
				int radius2 = radius * radius;

				for ( int i = - radius; i <= radius; i ++ ) {

					int jMax = int( sqrt( float( radius2 - i * i ) + 0.5 ) );
					float ox = float( i ) * spacing;
					vec3 row = direction + ox * tangent;

					for ( int j = 0; j <= jMax; j ++ ) {

						float oy = float( j ) * spacing;
						float r2 = ox * ox + oy * oy;
						float theta = atan( sqrt( r2 ) );
						float invR = inversesqrt( 1.0 + r2 );
						float weight = exp( falloff * theta * theta ) * invR * invR * invR;
						vec3 dy = oy * bitangent;

						color += weight * sampleSource( row + dy );
						weightSum += weight;

						// Mirrored taps share Gaussian and solid angle weights.
						if ( j > 0 ) {

							color += weight * sampleSource( row - dy );
							weightSum += weight;

						}

					}

				}

			} else {

				// Wide blurs pair every texel of the source with its antipode.
				for ( int axis = 0; axis < 3; axis ++ ) {

					for ( int y = 0; y < sourceSize; y ++ ) {

						for ( int x = 0; x < sourceSize; x ++ ) {

							vec2 st = ( vec2( float( x ), float( y ) ) + 0.5 ) * spacing - 1.0;

							vec3 d = axis == 0 ? vec3( 1.0, st ) : axis == 1 ? vec3( st.x, 1.0, st.y ) : vec3( st, 1.0 );
							float r2 = dot( d, d );
							float solidAngle = inversesqrt( r2 * r2 * r2 );
							float theta = acos( clamp( dot( direction, d * inversesqrt( r2 ) ), - 1.0, 1.0 ) );
							float weight = exp( falloff * theta * theta ) * solidAngle;

							color += weight * textureLod( envMap, d, level ).rgb;
							weightSum += weight;

							theta = PI - theta;
							weight = exp( falloff * theta * theta ) * solidAngle;

							color += weight * textureLod( envMap, - d, level ).rgb;
							weightSum += weight;

						}

					}

				}

			}

			gl_FragColor = vec4( color / weightSum, 1.0 );

		}
	`));let d=this._blurMaterial.uniforms;return d.envMap.value=u.texture,d.falloff.value=-.5/(l*l),d.level.value=Math.log2(u.width/o),d.sourceSize.value=o,d.radius.value=a>16?Math.ceil(4*l/s):0,this._cubeMapGenerator.render(n,0,this._blurMaterial),n}dispose(){this._sourceTarget!==null&&this._sourceTarget.dispose(),this._blurMaterial!==null&&this._blurMaterial.dispose(),this._cubeMapGenerator.dispose()}_getSourceTarget(e){let t=e.image,n=e.mapping===301||e.mapping===302?t[0].width||t[0].image.width:t.width/8,r=Math.min(Math.max(ri(n),ff),pf);return this._sourceTarget!==null&&this._sourceTarget.width!==r&&(this._sourceTarget.dispose(),this._sourceTarget=null),this._sourceTarget===null&&(this._sourceTarget=sf(r,!0,!1)),this._cubeMapGenerator.fromTexture(e,this._sourceTarget),this._sourceTarget}},Z={common:{diffuse:{value:new Y(0xffffff)},opacity:{value:1},map:{value:null},mapTransform:{value:new q},alphaMap:{value:null},alphaMapTransform:{value:new q},alphaTest:{value:0}},specularmap:{specularMap:{value:null},specularMapTransform:{value:new q}},envmap:{envMap:{value:null},envMapRotation:{value:new q},reflectivity:{value:1},ior:{value:1.5},refractionRatio:{value:.98},dfgLUT:{value:null}},aomap:{aoMap:{value:null},aoMapIntensity:{value:1},aoMapTransform:{value:new q}},lightmap:{lightMap:{value:null},lightMapIntensity:{value:1},lightMapTransform:{value:new q}},bumpmap:{bumpMap:{value:null},bumpMapTransform:{value:new q},bumpScale:{value:1}},normalmap:{normalMap:{value:null},normalMapTransform:{value:new q},normalScale:{value:new G(1,1)}},displacementmap:{displacementMap:{value:null},displacementMapTransform:{value:new q},displacementScale:{value:1},displacementBias:{value:0}},emissivemap:{emissiveMap:{value:null},emissiveMapTransform:{value:new q}},metalnessmap:{metalnessMap:{value:null},metalnessMapTransform:{value:new q}},roughnessmap:{roughnessMap:{value:null},roughnessMapTransform:{value:new q}},gradientmap:{gradientMap:{value:null}},fog:{fogDensity:{value:25e-5},fogNear:{value:1},fogFar:{value:2e3},fogColor:{value:new Y(0xffffff)}},lights:{ambientLightColor:{value:[]},sunLights:{value:[],properties:{direction:{},color:{}}},sunLightShadows:{value:[],properties:{shadowIntensity:1,shadowBias:{},shadowNormalBias:{},shadowRadius:{},shadowMapSize:{}}},sunShadowMatrix:{value:[]},sunShadowCascade:{value:[]},directionalLights:{value:[],properties:{direction:{},color:{}}},directionalLightShadows:{value:[],properties:{shadowIntensity:1,shadowBias:{},shadowNormalBias:{},shadowRadius:{},shadowMapSize:{}}},directionalShadowMatrix:{value:[]},spotLights:{value:[],properties:{color:{},position:{},direction:{},distance:{},coneCos:{},penumbraCos:{},decay:{}}},spotLightShadows:{value:[],properties:{shadowIntensity:1,shadowBias:{},shadowNormalBias:{},shadowRadius:{},shadowMapSize:{}}},spotLightMap:{value:[]},spotLightMatrix:{value:[]},pointLights:{value:[],properties:{color:{},position:{},decay:{},distance:{}}},pointLightShadows:{value:[],properties:{shadowIntensity:1,shadowBias:{},shadowNormalBias:{},shadowRadius:{},shadowMapSize:{},shadowCameraNear:{},shadowCameraFar:{}}},pointShadowMatrix:{value:[]},hemisphereLights:{value:[],properties:{direction:{},skyColor:{},groundColor:{}}},rectAreaLights:{value:[],properties:{color:{},position:{},width:{},height:{}}},ltc_1:{value:null},ltc_2:{value:null},probesSH:{value:[]},probesMin:{value:[]},probesMax:{value:[]},probesResolution:{value:[]},probesIntensity:{value:[]}},points:{diffuse:{value:new Y(0xffffff)},opacity:{value:1},size:{value:1},scale:{value:1},map:{value:null},alphaMap:{value:null},alphaMapTransform:{value:new q},alphaTest:{value:0},uvTransform:{value:new q}},sprite:{diffuse:{value:new Y(0xffffff)},opacity:{value:1},center:{value:new G(.5,.5)},rotation:{value:0},map:{value:null},mapTransform:{value:new q},alphaMap:{value:null},alphaMapTransform:{value:new q},alphaTest:{value:0}}},hf={basic:{uniforms:tu([Z.common,Z.specularmap,Z.envmap,Z.aomap,Z.lightmap,Z.fog]),vertexShader:X.meshbasic_vert,fragmentShader:X.meshbasic_frag},lambert:{uniforms:tu([Z.common,Z.specularmap,Z.envmap,Z.aomap,Z.lightmap,Z.emissivemap,Z.bumpmap,Z.normalmap,Z.displacementmap,Z.fog,Z.lights,{emissive:{value:new Y(0)},envMapIntensity:{value:1}}]),vertexShader:X.meshlambert_vert,fragmentShader:X.meshlambert_frag},phong:{uniforms:tu([Z.common,Z.specularmap,Z.envmap,Z.aomap,Z.lightmap,Z.emissivemap,Z.bumpmap,Z.normalmap,Z.displacementmap,Z.fog,Z.lights,{emissive:{value:new Y(0)},specular:{value:new Y(1118481)},shininess:{value:30},envMapIntensity:{value:1}}]),vertexShader:X.meshphong_vert,fragmentShader:X.meshphong_frag},standard:{uniforms:tu([Z.common,Z.envmap,Z.aomap,Z.lightmap,Z.emissivemap,Z.bumpmap,Z.normalmap,Z.displacementmap,Z.roughnessmap,Z.metalnessmap,Z.fog,Z.lights,{emissive:{value:new Y(0)},roughness:{value:1},metalness:{value:0},envMapIntensity:{value:1}}]),vertexShader:X.meshphysical_vert,fragmentShader:X.meshphysical_frag},toon:{uniforms:tu([Z.common,Z.aomap,Z.lightmap,Z.emissivemap,Z.bumpmap,Z.normalmap,Z.displacementmap,Z.gradientmap,Z.fog,Z.lights,{emissive:{value:new Y(0)}}]),vertexShader:X.meshtoon_vert,fragmentShader:X.meshtoon_frag},matcap:{uniforms:tu([Z.common,Z.bumpmap,Z.normalmap,Z.displacementmap,Z.fog,{matcap:{value:null}}]),vertexShader:X.meshmatcap_vert,fragmentShader:X.meshmatcap_frag},points:{uniforms:tu([Z.points,Z.fog]),vertexShader:X.points_vert,fragmentShader:X.points_frag},dashed:{uniforms:tu([Z.common,Z.fog,{scale:{value:1},dashSize:{value:1},totalSize:{value:2}}]),vertexShader:X.linedashed_vert,fragmentShader:X.linedashed_frag},depth:{uniforms:tu([Z.common,Z.displacementmap]),vertexShader:X.depth_vert,fragmentShader:X.depth_frag},normal:{uniforms:tu([Z.common,Z.bumpmap,Z.normalmap,Z.displacementmap,{opacity:{value:1}}]),vertexShader:X.meshnormal_vert,fragmentShader:X.meshnormal_frag},sprite:{uniforms:tu([Z.sprite,Z.fog]),vertexShader:X.sprite_vert,fragmentShader:X.sprite_frag},background:{uniforms:{uvTransform:{value:new q},t2D:{value:null},backgroundIntensity:{value:1}},vertexShader:X.background_vert,fragmentShader:X.background_frag},backgroundCube:{uniforms:{envMap:{value:null},backgroundBlurriness:{value:0},backgroundIntensity:{value:1},backgroundRotation:{value:new q}},vertexShader:X.backgroundCube_vert,fragmentShader:X.backgroundCube_frag},cube:{uniforms:{tCube:{value:null},tFlip:{value:-1},opacity:{value:1}},vertexShader:X.cube_vert,fragmentShader:X.cube_frag},equirect:{uniforms:{tEquirect:{value:null}},vertexShader:X.equirect_vert,fragmentShader:X.equirect_frag},distance:{uniforms:tu([Z.common,Z.displacementmap,{referencePosition:{value:new K},nearDistance:{value:1},farDistance:{value:1e3}}]),vertexShader:X.distance_vert,fragmentShader:X.distance_frag},shadow:{uniforms:tu([Z.lights,Z.fog,{color:{value:new Y(0)},opacity:{value:1}}]),vertexShader:X.shadow_vert,fragmentShader:X.shadow_frag}};hf.physical={uniforms:tu([hf.standard.uniforms,{clearcoat:{value:0},clearcoatMap:{value:null},clearcoatMapTransform:{value:new q},clearcoatNormalMap:{value:null},clearcoatNormalMapTransform:{value:new q},clearcoatNormalScale:{value:new G(1,1)},clearcoatRoughness:{value:0},clearcoatRoughnessMap:{value:null},clearcoatRoughnessMapTransform:{value:new q},diffuseRoughness:{value:0},diffuseRoughnessMap:{value:null},diffuseRoughnessMapTransform:{value:new q},dispersion:{value:0},retroreflectivity:{value:0},iridescence:{value:0},iridescenceMap:{value:null},iridescenceMapTransform:{value:new q},iridescenceIOR:{value:1.3},iridescenceThicknessMinimum:{value:100},iridescenceThicknessMaximum:{value:400},iridescenceThicknessMap:{value:null},iridescenceThicknessMapTransform:{value:new q},sheen:{value:0},sheenColor:{value:new Y(0)},sheenColorMap:{value:null},sheenColorMapTransform:{value:new q},sheenRoughness:{value:1},sheenRoughnessMap:{value:null},sheenRoughnessMapTransform:{value:new q},transmission:{value:0},transmissionMap:{value:null},transmissionMapTransform:{value:new q},transmissionSamplerSize:{value:new G},transmissionSamplerMap:{value:null},thickness:{value:0},thicknessMap:{value:null},thicknessMapTransform:{value:new q},attenuationDistance:{value:0},attenuationColor:{value:new Y(0)},specularColor:{value:new Y(1,1,1)},specularColorMap:{value:null},specularColorMapTransform:{value:new q},specularIntensity:{value:1},specularIntensityMap:{value:null},specularIntensityMapTransform:{value:new q},anisotropyVector:{value:new G},anisotropyMap:{value:null},anisotropyMapTransform:{value:new q}}]),vertexShader:X.meshphysical_vert,fragmentShader:X.meshphysical_frag};var gf={r:0,b:0,g:0},_f=new Ei,vf=new q;vf.set(-1,0,0,0,1,0,0,0,1);function yf(e,t,n,r,i,a){let o=new Y(0),s=i===!0?0:1,c,l,u=null,d=0,f=null,p=new WeakMap,m=null;function h(n){let r=n.isScene===!0?n.background:null;if(r&&r.isTexture){let i=r.mapping;r=(i===301||i===302||i===303||i===304)&&n.backgroundBlurriness>0&&r.isPMREMTexture===!1?function(t){let n=t.background,r=p.get(t);r===void 0&&(r={texture:null,version:0,blurriness:0,renderTarget:null,onTextureDispose:function(){r.texture.removeEventListener(`dispose`,r.onTextureDispose),r.texture=null,r.renderTarget.dispose(),r.renderTarget=null}},p.set(t,r));let i=t.backgroundBlurriness;if(r.texture!==n||r.version!==n.pmremVersion||r.blurriness!==i){let t=n.image;if(!(t&&(n.isCubeTexture===!0?t.length===6&&t.includes(void 0)===!1:t.height>0)))return null;m===null&&(m=new mf(e)),r.renderTarget=m.fromTexture(n,i,r.renderTarget),r.texture!==n&&(r.texture!==null&&r.texture.removeEventListener(`dispose`,r.onTextureDispose),n.addEventListener(`dispose`,r.onTextureDispose),r.texture=n),r.version=n.pmremVersion,r.blurriness=i}return r.renderTarget.texture}(n):t.get(r)}return r}function g(t,r){t.getRGB(gf,ru(e)),n.buffers.color.setClear(gf.r,gf.g,gf.b,r,a)}return{getClearColor:function(){return o},setClearColor:function(e,t=1){o.set(e),s=t,g(o,s)},getClearAlpha:function(){return s},setClearAlpha:function(e){s=e,g(o,s)},render:function(t){let r=!1,i=h(t);i===null?g(o,s):i&&i.isColor&&(g(i,1),r=!0);let c=e.xr.getEnvironmentBlendMode();c===`additive`?n.buffers.color.setClear(0,0,0,1,a):c===`alpha-blend`&&n.buffers.color.setClear(0,0,0,0,a),(e.autoClear||r)&&(n.buffers.depth.setTest(!0),n.buffers.depth.setMask(!0),n.buffers.color.setMask(!0),e.clear(e.autoClearColor,e.autoClearDepth,e.autoClearStencil))},addToRenderList:function(t,n){let i=h(n);i&&i.isCubeTexture?(l===void 0&&(l=new dl(new Tl(1,1,1),new su({name:`BackgroundCubeMaterial`,uniforms:eu(hf.backgroundCube.uniforms),vertexShader:hf.backgroundCube.vertexShader,fragmentShader:hf.backgroundCube.fragmentShader,side:1,depthTest:!1,depthWrite:!1,fog:!1,allowOverride:!1})),l.geometry.deleteAttribute(`normal`),l.geometry.deleteAttribute(`uv`),l.onBeforeRender=function(e,t,n){this.matrixWorld.copyPosition(n.matrixWorld)},Object.defineProperty(l.material,"envMap",{get:function(){return this.uniforms.envMap.value}}),r.update(l)),l.material.uniforms.envMap.value=i,l.material.uniforms.backgroundBlurriness.value=n.backgroundBlurriness,l.material.uniforms.backgroundIntensity.value=n.backgroundIntensity,l.material.uniforms.backgroundRotation.value.setFromMatrix4(_f.makeRotationFromEuler(n.backgroundRotation)).transpose(),i.isRenderTargetTexture===!1&&l.material.uniforms.backgroundRotation.value.premultiply(vf),l.material.toneMapped=J.getTransfer(i.colorSpace)!==fr,(u!==i||d!==i.version||f!==e.toneMapping)&&(l.material.needsUpdate=!0,u=i,d=i.version,f=e.toneMapping),l.layers.enableAll(),t.unshift(l,l.geometry,l.material,0,0,null)):i&&i.isTexture&&(c===void 0&&(c=new dl(new El(2,2),new su({name:`BackgroundMaterial`,uniforms:eu(hf.background.uniforms),vertexShader:hf.background.vertexShader,fragmentShader:hf.background.fragmentShader,side:0,depthTest:!1,depthWrite:!1,fog:!1,allowOverride:!1})),c.geometry.deleteAttribute(`normal`),Object.defineProperty(c.material,"map",{get:function(){return this.uniforms.t2D.value}}),r.update(c)),c.material.uniforms.t2D.value=i,c.material.uniforms.backgroundIntensity.value=n.backgroundIntensity,c.material.toneMapped=J.getTransfer(i.colorSpace)!==fr,i.matrixAutoUpdate===!0&&i.updateMatrix(),c.material.uniforms.uvTransform.value.copy(i.matrix),(u!==i||d!==i.version||f!==e.toneMapping)&&(c.material.needsUpdate=!0,u=i,d=i.version,f=e.toneMapping),c.layers.enableAll(),t.unshift(c,c.geometry,c.material,0,0,null))},dispose:function(){l!==void 0&&(l.geometry.dispose(),l.material.dispose(),l=void 0),c!==void 0&&(c.geometry.dispose(),c.material.dispose(),c=void 0),p=new WeakMap,m!==null&&(m.dispose(),m=null)}}}function bf(e,t){let n=e.getParameter(e.MAX_VERTEX_ATTRIBS),r={},i=l(null),a=i,o=!1;function s(t){return e.bindVertexArray(t)}function c(t){return e.deleteVertexArray(t)}function l(e){let t=[],r=[],i=[];for(let e=0;e<n;e++)t[e]=0,r[e]=0,i[e]=0;return{geometry:null,program:null,wireframe:!1,newAttributes:t,enabledAttributes:r,attributeDivisors:i,object:e,attributes:{},index:null}}function u(){let e=a.newAttributes;for(let t=0,n=e.length;t<n;t++)e[t]=0}function d(e){f(e,0)}function f(t,n){let r=a.newAttributes,i=a.enabledAttributes,o=a.attributeDivisors;r[t]=1,i[t]===0&&(e.enableVertexAttribArray(t),i[t]=1),o[t]!==n&&(e.vertexAttribDivisor(t,n),o[t]=n)}function p(){let t=a.newAttributes,n=a.enabledAttributes;for(let r=0,i=n.length;r<i;r++)n[r]!==t[r]&&(e.disableVertexAttribArray(r),n[r]=0)}function m(t,n,r,i,a,o,s){s===!0?e.vertexAttribIPointer(t,n,r,a,o):e.vertexAttribPointer(t,n,r,i,a,o)}function h(){g(),o=!0,a!==i&&(a=i,s(a.object))}function g(){i.geometry=null,i.program=null,i.wireframe=!1}return{setup:function(n,i,c,h,g){let _=!1,v=function(t,n,i,a){let o=a.wireframe===!0,s=r[n.id];s===void 0&&(s={},r[n.id]=s);let c=t.isInstancedMesh===!0?t.id:0,u=s[c];u===void 0&&(u={},s[c]=u);let d=u[i.id];d===void 0&&(d={},u[i.id]=d);let f=d[o];return f===void 0&&(f=l(e.createVertexArray()),d[o]=f),f}(n,h,c,i);a!==v&&(a=v,s(a.object)),(_=function(e,t,n,r){let i=a.attributes,o=t.attributes,s=0,c=n.getAttributes();for(let t in c)if(c[t].location>=0){let n=i[t],r=o[t];if(r===void 0&&(t===`instanceMatrix`&&e.instanceMatrix&&(r=e.instanceMatrix),t===`instanceColor`&&e.instanceColor&&(r=e.instanceColor)),n===void 0||n.attribute!==r||r&&n.data!==r.data)return!0;s++}return a.attributesNum!==s||a.index!==r}(n,h,c,g))&&function(e,t,n,r){let i={},o=t.attributes,s=0,c=n.getAttributes();for(let t in c)if(c[t].location>=0){let n=o[t];n===void 0&&(t===`instanceMatrix`&&e.instanceMatrix&&(n=e.instanceMatrix),t===`instanceColor`&&e.instanceColor&&(n=e.instanceColor));let r={};r.attribute=n,n&&n.data&&(r.data=n.data),i[t]=r,s++}a.attributes=i,a.attributesNum=s,a.index=r}(n,h,c,g),g!==null&&t.update(g,e.ELEMENT_ARRAY_BUFFER),(_||o)&&(o=!1,function(n,r,i,a){u();let o=a.attributes,s=i.getAttributes(),c=r.defaultAttributeValues;for(let r in s){let i=s[r];if(i.location>=0){let s=o[r];if(s===void 0&&(r===`instanceMatrix`&&n.instanceMatrix&&(s=n.instanceMatrix),r===`instanceColor`&&n.instanceColor&&(s=n.instanceColor)),s!==void 0){let r=s.normalized,o=s.itemSize,c=t.get(s);if(c===void 0)continue;let l=c.buffer,u=c.type,p=c.bytesPerElement,h=u===e.INT||u===e.UNSIGNED_INT||s.gpuType===1013;if(s.isInterleavedBufferAttribute){let t=s.data,c=t.isInterleavedBuffer===!0?t.stride:t.itemSize,g=s.offset;if(t.isInstancedInterleavedBuffer||t.isInstancedBufferAttribute){for(let e=0;e<i.locationSize;e++)f(i.location+e,t.meshPerAttribute);n.isInstancedMesh!==!0&&a._maxInstanceCount===void 0&&(a._maxInstanceCount=t.meshPerAttribute*t.count)}else for(let e=0;e<i.locationSize;e++)d(i.location+e);e.bindBuffer(e.ARRAY_BUFFER,l);for(let e=0;e<i.locationSize;e++)m(i.location+e,o/i.locationSize,u,r,c*p,(g+o/i.locationSize*e)*p,h)}else{if(s.isInstancedBufferAttribute){for(let e=0;e<i.locationSize;e++)f(i.location+e,s.meshPerAttribute);n.isInstancedMesh!==!0&&a._maxInstanceCount===void 0&&(a._maxInstanceCount=s.meshPerAttribute*s.count)}else for(let e=0;e<i.locationSize;e++)d(i.location+e);e.bindBuffer(e.ARRAY_BUFFER,l);for(let e=0;e<i.locationSize;e++)m(i.location+e,o/i.locationSize,u,r,o*p,o/i.locationSize*e*p,h)}}else if(c!==void 0){let t=c[r];if(t!==void 0)switch(t.length){case 2:e.vertexAttrib2fv(i.location,t);break;case 3:e.vertexAttrib3fv(i.location,t);break;case 4:e.vertexAttrib4fv(i.location,t);break;default:e.vertexAttrib1fv(i.location,t)}}}}p()}(n,i,c,h),g!==null&&e.bindBuffer(e.ELEMENT_ARRAY_BUFFER,t.get(g).buffer))},reset:h,resetDefaultState:g,dispose:function(){h();for(let e in r){let t=r[e];for(let e in t){let n=t[e];for(let e in n){let t=n[e];for(let e in t)c(t[e].object),delete t[e];delete n[e]}}delete r[e]}},releaseStatesOfGeometry:function(e){if(r[e.id]===void 0)return;let t=r[e.id];for(let e in t){let n=t[e];for(let e in n){let t=n[e];for(let e in t)c(t[e].object),delete t[e];delete n[e]}}delete r[e.id]},releaseStatesOfObject:function(e){for(let t in r){let n=r[t],i=e.isInstancedMesh===!0?e.id:0,a=n[i];if(a!==void 0){for(let e in a){let t=a[e];for(let e in t)c(t[e].object),delete t[e];delete a[e]}delete n[i],Object.keys(n).length===0&&delete r[t]}}},releaseStatesOfProgram:function(e){for(let t in r){let n=r[t];for(let t in n){let r=n[t];if(r[e.id]===void 0)continue;let i=r[e.id];for(let e in i)c(i[e].object),delete i[e];delete r[e.id]}}},initAttributes:u,enableAttribute:d,disableUnusedAttributes:p}}function xf(e,t,n){let r;this.setMode=function(e){r=e},this.render=function(t,i){e.drawArrays(r,t,i),n.update(i,r,1)},this.renderInstances=function(t,i,a){a!==0&&(e.drawArraysInstanced(r,t,i,a),n.update(i,r,a))},this.renderMultiDraw=function(e,i,a){if(a===0)return;t.get(`WEBGL_multi_draw`).multiDrawArraysWEBGL(r,e,0,i,0,a);let o=0;for(let e=0;e<a;e++)o+=i[e];n.update(o,r,1)}}function Sf(e,t,n,r){let i;function a(t){if(t===`highp`){if(e.getShaderPrecisionFormat(e.VERTEX_SHADER,e.HIGH_FLOAT).precision>0&&e.getShaderPrecisionFormat(e.FRAGMENT_SHADER,e.HIGH_FLOAT).precision>0)return`highp`;t=`mediump`}return t===`mediump`&&e.getShaderPrecisionFormat(e.VERTEX_SHADER,e.MEDIUM_FLOAT).precision>0&&e.getShaderPrecisionFormat(e.FRAGMENT_SHADER,e.MEDIUM_FLOAT).precision>0?`mediump`:`lowp`}let o=n.precision===void 0?`highp`:n.precision,s=a(o);s!==o&&(H(`WebGLRenderer:`,o,`not supported, using`,s,`instead.`),o=s);let c=n.reversedDepthBuffer===!0&&t.has(`EXT_clip_control`),l=n.logarithmicDepthBuffer===!0&&c===!1;n.reversedDepthBuffer===!0&&c===!1&&H(`WebGLRenderer: Unable to use reversed depth buffer due to missing EXT_clip_control extension. Fallback to default depth buffer.`),n.logarithmicDepthBuffer===!0&&c===!0&&H(`WebGLRenderer: Logarithmic depth buffer is ignored when reversed depth buffer is enabled.`);let u=e.getParameter(e.MAX_TEXTURE_IMAGE_UNITS),d=e.getParameter(e.MAX_VERTEX_TEXTURE_IMAGE_UNITS),f=e.getParameter(e.MAX_TEXTURE_SIZE),p=e.getParameter(e.MAX_CUBE_MAP_TEXTURE_SIZE),m=e.getParameter(e.MAX_VERTEX_ATTRIBS),h=e.getParameter(e.MAX_VERTEX_UNIFORM_VECTORS),g=e.getParameter(e.MAX_VARYING_VECTORS),_=e.getParameter(e.MAX_FRAGMENT_UNIFORM_VECTORS),v=e.getParameter(e.MAX_SAMPLES),y=e.getParameter(e.SAMPLES);return{isWebGL2:!0,getMaxAnisotropy:function(){if(i!==void 0)return i;if(t.has(`EXT_texture_filter_anisotropic`)===!0){let n=t.get(`EXT_texture_filter_anisotropic`);i=e.getParameter(n.MAX_TEXTURE_MAX_ANISOTROPY_EXT)}else i=0;return i},getMaxPrecision:a,textureFormatReadable:function(t){return t===1023||r.convert(t)===e.getParameter(e.IMPLEMENTATION_COLOR_READ_FORMAT)},textureTypeReadable:function(n){let i=n===1016&&(t.has(`EXT_color_buffer_half_float`)||t.has(`EXT_color_buffer_float`));return!(n!==1009&&n!==1015&&!i&&r.convert(n)!==e.getParameter(e.IMPLEMENTATION_COLOR_READ_TYPE))},precision:o,logarithmicDepthBuffer:l,reversedDepthBuffer:c,maxTextures:u,maxVertexTextures:d,maxTextureSize:f,maxCubemapSize:p,maxAttributes:m,maxVertexUniforms:h,maxVaryings:g,maxFragmentUniforms:_,maxSamples:v,samples:y}}function Cf(e){let t=this,n=null,r=0,i=!1,a=!1,o=new fc,s=new q,c={value:null,needsUpdate:!1};this.uniform=c,this.numPlanes=0,this.numIntersection=0,this.init=function(e,t){let n=e.length!==0||t||r!==0||i;return i=t,r=e.length,n},this.beginShadows=function(){a=!0,l(null)},this.endShadows=function(){a=!1},this.setGlobalState=function(e,t){n=l(e,t,0)},this.setState=function(o,s,u){let d=o.clippingPlanes,f=o.clipIntersection,p=o.clipShadows,m=e.get(o);if(!i||d===null||d.length===0||a&&!p)a?l(null):(c.value!==n&&(c.value=n,c.needsUpdate=r>0),t.numPlanes=r,t.numIntersection=0);else{let e=a?0:r,t=e*4,i=m.clippingState||null;c.value=i,i=l(d,s,t,u);for(let e=0;e!==t;++e)i[e]=n[e];m.clippingState=i,this.numIntersection=f?this.numPlanes:0,this.numPlanes+=e}};function l(e,n,r,i){let a=e===null?0:e.length,l=null;if(a!==0){if(l=c.value,i!==!0||l===null){let t=r+a*4,i=n.matrixWorldInverse;s.getNormalMatrix(i),(l===null||l.length<t)&&(l=new Float32Array(t));for(let t=0,n=r;t!==a;++t,n+=4)o.copy(e[t]).applyMatrix4(i,s),o.normal.toArray(l,n),l[n+3]=o.constant}c.value=l,c.needsUpdate=!0}return t.numPlanes=a,t.numIntersection=0,l}}var wf=256,Tf=3,Ef=20,ep=256,tp=16,np=3,rp=new K,ip=new Y,ap=class e{constructor(e){this._renderer=e,this._cubeSize=0,this._sourceTarget=null,this._cubeMapGenerator=new of(e,`PMREM`),this._blurMaterial=null,this._ggxMaterial=null,this._integrationMaterial=null}fromScene(e,t=0,n=.1,r=100,i={}){let{size:a=256,position:o=rp}=i,s=this._renderer;this._setSize(a);let c=this._allocateTarget(),l=this._getSourceTarget(!0);t>0&&(l.texture.mipmapsAutoUpdate=!1);let u=s.autoClear,d=s.autoClearColor,f=s.autoClearDepth,p=s.autoClearStencil,m=e.background;s.autoClear=!0,s.autoClearColor=!0,s.autoClearDepth=!0,s.autoClearStencil=!0,m===null&&(e.background=s.getClearColor(ip));let h=new gd(n,r,l);return h.position.copy(o),h.update(s,e),s.autoClear=u,s.autoClearColor=d,s.autoClearDepth=f,s.autoClearStencil=p,e.background=m,t>0&&(l.texture.mipmapsAutoUpdate=!0,this._blur(c,t)),this._applyPMREM(c),c}fromEquirectangular(e,t=null){return this._fromTexture(e,t)}fromCubemap(e,t=null){return this._fromTexture(e,t)}compileCubemapShader(){this._cubeMapGenerator.compileCubemapShader()}compileEquirectangularShader(){this._cubeMapGenerator.compileEquirectangularShader()}dispose(){this._sourceTarget!==null&&this._sourceTarget.dispose(),this._blurMaterial!==null&&this._blurMaterial.dispose(),this._ggxMaterial!==null&&this._ggxMaterial.dispose(),this._integrationMaterial!==null&&this._integrationMaterial.dispose(),this._cubeMapGenerator.dispose()}static lodToRoughness(e,t){return t>0?1-Math.sqrt(1-e/t):0}_setSize(e){this._cubeSize=Math.max(wf,ri(e))}_fromTexture(e,t){e.mapping===301||e.mapping===302?this._setSize(e.image.length===0?wf:e.image[0].width||e.image[0].image.width):this._setSize(e.image.width/4);let n=t||this._allocateTarget();return this._cubeMapGenerator.fromTexture(e,this._getSourceTarget()),this._applyPMREM(n),n}_allocateTarget(){let e=this._cubeSize,t=sf(e,!1,!1),n=Math.log2(e)-Tf;for(let r=0;r<=n;r++)t.texture.mipmaps.push({width:e>>r,height:e>>r});return t.texture.name=`PMREM`,t.texture.isPMREMTexture=!0,t}_getSourceTarget(e=!1){let t=this._cubeSize,n=this._sourceTarget;return(n===null||n.width!==t||e&&n.depthBuffer===!1)&&(n!==null&&n.dispose(),this._sourceTarget=sf(t,!0,e)),this._sourceTarget}_applyPMREM(t){this._ggxMaterial===null&&(this._ggxMaterial=cf(`PMREMGGXConvolution`,{envMap:{value:null},roughness:{value:0},lodBias:{value:0}},`

		#define GGX_SAMPLES ${ep}u

		varying vec3 vWorldDirection;

		uniform samplerCube envMap;
		uniform float roughness;
		uniform float lodBias;

		#include <common>

		// Van der Corput radical inverse
		float radicalInverse_VdC( uint bits ) {

			bits = ( bits << 16u ) | ( bits >> 16u );
			bits = ( ( bits & 0x55555555u ) << 1u ) | ( ( bits & 0xAAAAAAAAu ) >> 1u );
			bits = ( ( bits & 0x33333333u ) << 2u ) | ( ( bits & 0xCCCCCCCCu ) >> 2u );
			bits = ( ( bits & 0x0F0F0F0Fu ) << 4u ) | ( ( bits & 0xF0F0F0F0u ) >> 4u );
			bits = ( ( bits & 0x00FF00FFu ) << 8u ) | ( ( bits & 0xFF00FF00u ) >> 8u );
			return float( bits ) * 2.3283064365386963e-10; // / 0x100000000

		}

		// Hammersley sequence
		vec2 hammersley( uint i, uint N ) {

			return vec2( float( i ) / float( N ), radicalInverse_VdC( i ) );

		}

		void main() {

			vec3 N = normalize( vWorldDirection );

			// For very low roughness, just sample the environment directly
			if ( roughness < 0.001 ) {

				gl_FragColor = vec4( textureLod( envMap, N, 0.0 ).rgb, 1.0 );
				return;

			}

			float alpha = roughness * roughness;
			float alpha2 = alpha * alpha;

			// Tangent space basis for VNDF sampling
			vec3 up = abs( N.z ) < 0.999 ? vec3( 0.0, 0.0, 1.0 ) : vec3( 1.0, 0.0, 0.0 );
			vec3 tangent = normalize( cross( up, N ) );
			vec3 bitangent = cross( N, tangent );

			vec3 prefilteredColor = vec3( 0.0 );
			float totalWeight = 0.0;

			for ( uint i = 0u; i < GGX_SAMPLES; i ++ ) {

				vec2 Xi = hammersley( i, GGX_SAMPLES );

				// With V = N, sample the reflected direction directly.
				float invQ = 1.0 / ( 1.0 - Xi.x + alpha2 * Xi.x );
				float NdotL = ( 1.0 - Xi.x - alpha2 * Xi.x ) * invQ;

				if ( NdotL > 0.0 ) {

					float phi = 2.0 * PI * Xi.y;
					float sinTheta = 2.0 * alpha * sqrt( Xi.x * ( 1.0 - Xi.x ) ) * invQ;
					vec3 L = N * NdotL + ( tangent * cos( phi ) + bitangent * sin( phi ) ) * sinTheta;

					// Match the source mip to the sample's solid angle. The terms
					// independent of the sample are precomputed in lodBias.
					float d = alpha2 * invQ;
					float lod = max( log2( d ) + lodBias, 0.0 );

					// Weight by NdotL for the split-sum approximation
					prefilteredColor += textureLod( envMap, L, lod ).rgb * NdotL;
					totalWeight += NdotL;

				}

			}

			gl_FragColor = vec4( prefilteredColor / totalWeight, 1.0 );

		}
	`),this._integrationMaterial=cf(`PMREMGGXIntegration`,{envMap:{value:null},roughness:{value:0},sourceLod:{value:0},sourceSize:{value:tp}},`

		varying vec3 vWorldDirection;

		uniform samplerCube envMap;
		uniform float roughness;
		uniform float sourceLod;
		uniform int sourceSize;

		void main() {

			vec3 N = normalize( vWorldDirection );

			float alpha = roughness * roughness;
			float alpha2 = alpha * alpha;

			float texelSize = 2.0 / float( sourceSize );

			vec3 prefilteredColor = vec3( 0.0 );
			float totalWeight = 0.0;

			// Pair opposite texels: only the one in N's hemisphere contributes.
			for ( int face = 0; face < 3; face ++ ) {

				for ( int y = 0; y < sourceSize; y ++ ) {

					for ( int x = 0; x < sourceSize; x ++ ) {

						vec2 uv = ( vec2( x, y ) + 0.5 ) * texelSize - 1.0;
						vec3 texelDirection = face == 0 ? vec3( 1.0, uv ) : ( face == 1 ? vec3( uv.x, 1.0, uv.y ) : vec3( uv, 1.0 ) );

						float invDistance = inversesqrt( 1.0 + dot( uv, uv ) );
						float NdotL = dot( N, texelDirection );
						texelDirection *= NdotL < 0.0 ? - 1.0 : 1.0;
						NdotL = abs( NdotL ) * invDistance;

						// With V = N, NdotH squared is ( 1 + NdotL ) / 2. Common factors
						// in the GGX distribution and texel solid angle cancel when normalized.
						float d = 1.0 + alpha2 + ( alpha2 - 1.0 ) * NdotL;
						float weight = NdotL * invDistance * invDistance * invDistance / ( d * d );

						prefilteredColor += textureLod( envMap, texelDirection, sourceLod ).rgb * weight;
						totalWeight += weight;

					}

				}

			}

			gl_FragColor = vec4( prefilteredColor / totalWeight, 1.0 );

		}
	`));let n=this._cubeSize,r=t.texture.mipmaps.length-1,i=this._ggxMaterial.uniforms;i.envMap.value=this._sourceTarget.texture;let a=this._integrationMaterial.uniforms;a.envMap.value=this._sourceTarget.texture,a.sourceLod.value=Math.log2(n/tp);for(let o=0;o<=r;o++){let s=e.lodToRoughness(o,r);if(o>r-np)a.roughness.value=s,this._cubeMapGenerator.render(t,o,this._integrationMaterial);else{let e=s>0?Math.log2(n)+.5*Math.log2(6/(ep*s**4))+.5:0;i.roughness.value=s,i.lodBias.value=e,this._cubeMapGenerator.render(t,o,this._ggxMaterial)}}}_blur(e,t){this._blurMaterial===null&&(this._blurMaterial=cf(`PMREMSphericalGaussianBlur`,{envMap:{value:null},sigma:{value:0}},`

		#define SAMPLES ${Ef}
		#define GOLDEN_ANGLE 2.39996322973

		varying vec3 vWorldDirection;

		uniform samplerCube envMap;
		uniform float sigma;

		#include <common>

		void main() {

			vec3 outputDirection = normalize( vWorldDirection );

			vec3 up = abs( outputDirection.z ) < 0.999 ? vec3( 0.0, 0.0, 1.0 ) : vec3( 1.0, 0.0, 0.0 );
			vec3 tangent = normalize( cross( up, outputDirection ) );
			vec3 bitangent = cross( outputDirection, tangent );

			// Truncate the kernel at three standard deviations or at the antipode.
			float thetaMax = min( 3.0 * sigma, PI );
			float truncation = 1.0 - exp( - 0.5 * thetaMax * thetaMax / ( sigma * sigma ) );

			vec3 accumColor = vec3( 0.0 );
			float accumWeight = 0.0;

			for ( int i = 0; i < SAMPLES; i ++ ) {

				// Stratified inverse-CDF sampling of the Gaussian, placed on a golden-angle spiral.
				float stratum = ( float( i ) + 0.5 ) / float( SAMPLES );
				float theta = sigma * sqrt( - 2.0 * log( 1.0 - stratum * truncation ) );
				float phi = float( i ) * GOLDEN_ANGLE;

				vec3 offset = cos( phi ) * tangent + sin( phi ) * bitangent;
				vec3 sampleDirection = cos( theta ) * outputDirection + sin( theta ) * offset;

				// Correct the planar sample density to solid angle.
				float weight = sin( theta ) / theta;

				accumColor += weight * textureLod( envMap, sampleDirection, 0.0 ).rgb;
				accumWeight += weight;

			}

			gl_FragColor = vec4( accumColor / accumWeight, 1.0 );

		}
	`));let n=this._blurMaterial,r=n.uniforms,i=this._sourceTarget;r.sigma.value=Math.min(t,Math.PI)/Math.SQRT2,r.envMap.value=i.texture,this._cubeMapGenerator.render(e,0,n),r.envMap.value=e.texture,this._cubeMapGenerator.render(i,0,n)}};function op(e){let t=new WeakMap,n=new WeakMap,r=null;function i(e,t){return t===303?e.mapping=301:t===304&&(e.mapping=302),e}function a(e){let n=e.target;n.removeEventListener(`dispose`,a);let r=t.get(n);r!==void 0&&(t.delete(n),r.dispose())}function o(e){let t=e.target;t.removeEventListener(`dispose`,o);let r=n.get(t);r!==void 0&&(n.delete(t),r.dispose())}return{get:function(s,c=!1){return s==null?null:c?function(t){if(t&&t.isTexture&&t.isPMREMTexture!==!0){let i=t.mapping,a=i===303||i===304,s=i===301||i===302;if(a||s){let i=n.get(t),c=i===void 0?0:i.texture.pmremVersion;if(t.isRenderTargetTexture&&t.pmremVersion!==c)return r===null&&(r=new ap(e)),i=a?r.fromEquirectangular(t,i):r.fromCubemap(t,i),i.texture.pmremVersion=t.pmremVersion,n.set(t,i),i.texture;if(i!==void 0)return i.texture;{let c=t.image;return a&&c&&c.height>0||s&&c&&function(e){let t=0;for(let n=0;n<6;n++)e[n]!==void 0&&t++;return t===6}(c)?(r===null&&(r=new ap(e)),i=a?r.fromEquirectangular(t):r.fromCubemap(t),i.texture.pmremVersion=t.pmremVersion,n.set(t,i),t.addEventListener(`dispose`,o),i.texture):null}}}return t}(s):function(n){if(n&&n.isTexture){let r=n.mapping;if(r===303||r===304){if(t.has(n))return i(t.get(n).texture,n.mapping);{let r=n.image;if(r&&r.height>0){let o=new af(r.height);return o.fromEquirectangularTexture(e,n),t.set(n,o),n.addEventListener(`dispose`,a),i(o.texture,n.mapping)}return null}}}return n}(s)},dispose:function(){t=new WeakMap,n=new WeakMap,r!==null&&(r.dispose(),r=null)}}}function sp(e){let t={};function n(n){if(t[n]!==void 0)return t[n];let r=e.getExtension(n);return t[n]=r,r}return{has:function(e){return n(e)!==null},init:function(){n(`EXT_color_buffer_float`),n(`WEBGL_clip_cull_distance`),n(`OES_texture_float_linear`),n(`EXT_color_buffer_half_float`),n(`WEBGL_multisampled_render_to_texture`),n(`WEBGL_render_shared_exponent`)},get:function(e){let t=n(e);return t===null&&Sr(`WebGLRenderer: `+e+` extension not supported.`),t}}}function cp(e,t,n,r){let i={},a=new WeakMap,o=new FinalizationRegistry(e=>delete i[e]);function s(e){c(e.target)}function c(e){e.index!==null&&t.remove(e.index);for(let n in e.attributes)t.remove(e.attributes[n]);e.removeEventListener(`dispose`,s),delete i[e.id],o.unregister(e);let c=a.get(e);c&&(t.remove(c),a.delete(e)),r.releaseStatesOfGeometry(e),e.isInstancedBufferGeometry===!0&&delete e._maxInstanceCount,n.memory.geometries--}function l(e){let n=e.index,r=e.attributes.position,i=0;if(r===void 0)return;let o=n===null?r.count-1:n.count,s=new(r.count>=65535?bs:ys)(Math.ceil(o/3)*6,1),c=s.array;if(n!==null){let e=n.array;i=n.version;for(let t=0,n=0;t<o;t+=3){let r=e[t+0],i=e[t+1],a=e[t+2];c[n++]=r,c[n++]=i,c[n++]=i,c[n++]=a,c[n++]=a,c[n++]=r}}else{i=r.version;for(let e=0,t=0;e<o;e+=3){let n=e+0,r=e+1,i=e+2;c[t++]=n,c[t++]=r,c[t++]=r,c[t++]=i,c[t++]=i,c[t++]=n}}s.version=i;let l=a.get(e);l&&t.remove(l),a.set(e,s)}return{get:function(e,t){return i[t.id]===void 0&&(t.addEventListener(`dispose`,s),i[t.id]=new WeakRef(t),o.register(t,t.id,t),n.memory.geometries++),t},update:function(n){let r=n.attributes;for(let n in r)t.update(r[n],e.ARRAY_BUFFER)},getWireframeAttribute:function(e){let t=a.get(e);if(t){let n=e.index;n!==null&&t.version<n.version&&l(e)}else l(e);return a.get(e)},dispose:function(){for(let e in i){let t=i[e].deref();t!==void 0&&c(t)}}}}function lp(e,t,n){let r,i,a;this.setMode=function(e){r=e},this.setIndex=function(e){i=e.type,a=e.bytesPerElement},this.render=function(t,o){e.drawElements(r,o,i,t*a),n.update(o,r,1)},this.renderInstances=function(t,o,s){s!==0&&(e.drawElementsInstanced(r,o,i,t*a,s),n.update(o,r,s))},this.renderMultiDraw=function(e,a,o){if(o===0)return;t.get(`WEBGL_multi_draw`).multiDrawElementsWEBGL(r,a,0,i,e,0,o);let s=0;for(let e=0;e<o;e++)s+=a[e];n.update(s,r,1)}}function up(e){let t={geometries:0,textures:0},n={frame:0,calls:0,triangles:0,points:0,lines:0};return{memory:t,render:n,programs:null,autoReset:!0,reset:function(){n.calls=0,n.triangles=0,n.points=0,n.lines=0},update:function(t,r,i){switch(n.calls++,r){case e.TRIANGLES:n.triangles+=t/3*i;break;case e.LINES:n.lines+=t/2*i;break;case e.LINE_STRIP:n.lines+=i*(t-1);break;case e.LINE_LOOP:n.lines+=i*t;break;case e.POINTS:n.points+=i*t;break;default:U(`WebGLInfo: Unknown draw mode:`,r)}}}}function dp(e,t,n){let r=new WeakMap,i=new xi;return{update:function(a,o,s){let c=a.morphTargetInfluences,l=o.morphAttributes.position||o.morphAttributes.normal||o.morphAttributes.color,u=l===void 0?0:l.length,d=r.get(o);if(d===void 0||d.count!==u){d!==void 0&&d.texture.dispose();let e=o.morphAttributes.position!==void 0,n=o.morphAttributes.normal!==void 0,a=o.morphAttributes.color!==void 0,s=o.morphAttributes.position||[],c=o.morphAttributes.normal||[],l=o.morphAttributes.color||[],f=0;e===!0&&(f=1),n===!0&&(f=2),a===!0&&(f=3);let p=o.attributes.position.count*f,m=1;p>t.maxTextureSize&&(m=Math.ceil(p/t.maxTextureSize),p=t.maxTextureSize);let h=new Float32Array(p*m*4*u),g=new wi(h,p,m,u);g.type=rt,g.needsUpdate=!0;let _=f*4;for(let t=0;t<u;t++){let r=s[t],o=c[t],u=l[t],d=p*m*4*t;for(let t=0;t<r.count;t++){let s=t*_;e===!0&&(i.fromBufferAttribute(r,t),h[d+s+0]=i.x,h[d+s+1]=i.y,h[d+s+2]=i.z,h[d+s+3]=0),n===!0&&(i.fromBufferAttribute(o,t),h[d+s+4]=i.x,h[d+s+5]=i.y,h[d+s+6]=i.z,h[d+s+7]=0),a===!0&&(i.fromBufferAttribute(u,t),h[d+s+8]=i.x,h[d+s+9]=i.y,h[d+s+10]=i.z,h[d+s+11]=u.itemSize===4?i.w:1)}}function v(){g.dispose(),r.delete(o),o.removeEventListener(`dispose`,v)}d={count:u,texture:g,size:new G(p,m)},r.set(o,d),o.addEventListener(`dispose`,v)}if(a.isInstancedMesh===!0&&a.morphTexture!==null)s.getUniforms().setValue(e,`morphTexture`,a.morphTexture,n);else{let t=0;for(let e=0;e<c.length;e++)t+=c[e];let n=o.morphTargetsRelative?1:1-t;s.getUniforms().setValue(e,`morphTargetBaseInfluence`,n),s.getUniforms().setValue(e,`morphTargetInfluences`,c)}s.getUniforms().setValue(e,`morphTargetsTexture`,d.texture,n),s.getUniforms().setValue(e,`morphTargetsTextureSize`,d.size)}}}function fp(e,t,n,r,i){let a=new WeakMap;function o(e){let t=e.target;t.removeEventListener(`dispose`,o),r.releaseStatesOfObject(t),n.remove(t.instanceMatrix),t.instanceColor!==null&&n.remove(t.instanceColor)}return{update:function(r){let s=i.render.frame,c=r.geometry,l=t.get(r,c);if(a.get(l)!==s&&(t.update(l),a.set(l,s)),r.isInstancedMesh&&(r.hasEventListener(`dispose`,o)===!1&&r.addEventListener(`dispose`,o),a.get(r)!==s&&(n.update(r.instanceMatrix,e.ARRAY_BUFFER),r.instanceColor!==null&&n.update(r.instanceColor,e.ARRAY_BUFFER),a.set(r,s))),r.isSkinnedMesh){let e=r.skeleton;a.get(e)!==s&&(e.update(),a.set(e,s))}return l},dispose:function(){a=new WeakMap}}}var pp={1:`LINEAR_TONE_MAPPING`,2:`REINHARD_TONE_MAPPING`,3:`CINEON_TONE_MAPPING`,4:`ACES_FILMIC_TONE_MAPPING`,6:`AGX_TONE_MAPPING`,7:`NEUTRAL_TONE_MAPPING`,5:`CUSTOM_TONE_MAPPING`};function mp(e,t,n,r,i,a){let o=new Ci(t,n,{type:e,depthBuffer:i,stencilBuffer:a,samples:r?4:0,storeMultisampledDepthBuffer:!1,storeMultisampledStencilBuffer:!1,resolveDepthBuffer:!1,resolveStencilBuffer:!1}),s=null,c=null,l=null,u=new cc;u.setAttribute(`position`,new xs([-1,3,0,-1,-1,0,3,-1,0],3)),u.setAttribute(`uv`,new xs([0,2,0,0,2,0],2));let d=new cu({uniforms:{tDiffuse:{value:null}},vertexShader:`
			precision highp float;

			uniform mat4 modelViewMatrix;
			uniform mat4 projectionMatrix;

			attribute vec3 position;
			attribute vec2 uv;

			varying vec2 vUv;

			void main() {
				vUv = uv;
				gl_Position = projectionMatrix * modelViewMatrix * vec4( position, 1.0 );
			}`,fragmentShader:`
			precision highp float;

			uniform sampler2D tDiffuse;

			varying vec2 vUv;

			#include <tonemapping_pars_fragment>
			#include <colorspace_pars_fragment>

			void main() {
				gl_FragColor = texture2D( tDiffuse, vUv );

				#ifdef LINEAR_TONE_MAPPING
					gl_FragColor.rgb = LinearToneMapping( gl_FragColor.rgb );
				#elif defined( REINHARD_TONE_MAPPING )
					gl_FragColor.rgb = ReinhardToneMapping( gl_FragColor.rgb );
				#elif defined( CINEON_TONE_MAPPING )
					gl_FragColor.rgb = CineonToneMapping( gl_FragColor.rgb );
				#elif defined( ACES_FILMIC_TONE_MAPPING )
					gl_FragColor.rgb = ACESFilmicToneMapping( gl_FragColor.rgb );
				#elif defined( AGX_TONE_MAPPING )
					gl_FragColor.rgb = AgXToneMapping( gl_FragColor.rgb );
				#elif defined( NEUTRAL_TONE_MAPPING )
					gl_FragColor.rgb = NeutralToneMapping( gl_FragColor.rgb );
				#elif defined( CUSTOM_TONE_MAPPING )
					gl_FragColor.rgb = CustomToneMapping( gl_FragColor.rgb );
				#endif

				#ifdef SRGB_TRANSFER
					gl_FragColor = sRGBTransferOETF( gl_FragColor );
				#endif
			}`,depthTest:!1,depthWrite:!1}),f=new dl(u,d),p=new fd(-1,1,1,-1,0,1),m=null,h=null,g=!1,_,v=null,y=[],b=!1,x=performance.now();this.setSize=function(e,t){o.setSize(e,t),s!==null&&s.setSize(e,t),c!==null&&c.setSize(e,t);for(let n=0;n<y.length;n++){let r=y[n];r.setSize&&r.setSize(e,t)}},this.setEffects=function(e){y=e,b=y.length>0&&y[0].isRenderPass===!0;let t=o.width,n=o.height;y.length>0&&s===null&&(s=new Ci(t,n,{type:it,depthBuffer:!1,stencilBuffer:!1}),c=new Ci(t,n,{type:it,depthBuffer:!1,stencilBuffer:!1}));let r=i===!0&&y.some(e=>e.needsDepthTexture===!0);r!==(o.depthTexture!==null)&&(r===!0&&l===null&&(l=new Sl(t,n),a===!0&&(l.format=ft,l.type=st)),o.dispose(),o.depthTexture=r?l:null,o.resolveDepthBuffer=r,o.storeMultisampledDepthBuffer=r);for(let e=0;e<y.length;e++){let i=y[e];i.setSize&&i.setSize(t,n),r&&i.needsDepthTexture===!0&&i.setDepthTexture&&i.setDepthTexture(l)}},this.begin=function(e,t){if(g||e.toneMapping===0&&y.length===0)return!1;if(v=t,t!==null){let e=t.width,n=t.height;(o.width!==e||o.height!==n)&&this.setSize(e,n)}return b===!1&&e.setRenderTarget(o),_=e.toneMapping,e.toneMapping=0,!0},this.hasRenderPass=function(){return b},this.end=function(e){e.toneMapping=_,g=!0;let t=performance.now(),n=(t-x)/1e3;x=t;let r=o,i=s;for(let t=0;t<y.length;t++){let a=y[t];a.enabled!==!1&&(a.render(e,i,r,n),a.needsSwap!==!1&&(r=i,i=i===s?c:s))}if(m!==e.outputColorSpace||h!==e.toneMapping){m=e.outputColorSpace,h=e.toneMapping,d.defines={},J.getTransfer(m)===`srgb`&&(d.defines.SRGB_TRANSFER=``);let t=pp[h];t&&(d.defines[t]=``),d.needsUpdate=!0}d.uniforms.tDiffuse.value=r.texture,e.setRenderTarget(v),e.render(f,p),v=null,g=!1},this.isCompositing=function(){return g},this.dispose=function(){o.dispose(),s!==null&&s.dispose(),c!==null&&c.dispose(),l!==null&&l.dispose(),u.dispose(),d.dispose()}}var hp=new bi,gp=new Sl(1,1),_p=new Cl(1),vp=new wi,yp=new Ti,bp=new xl,xp=[],Sp=[],Cp=new Float32Array(16),wp=new Float32Array(9),Tp=new Float32Array(4);function Ep(e,t,n){let r=e[0];if(r<=0||r>0)return e;let i=t*n,a=xp[i];if(a===void 0&&(a=new Float32Array(i),xp[i]=a),t!==0){r.toArray(a,0);for(let r=1,i=0;r!==t;++r)i+=n,e[r].toArray(a,i)}return a}function em(e,t){if(e.length!==t.length)return!1;for(let n=0,r=e.length;n<r;n++)if(e[n]!==t[n])return!1;return!0}function tm(e,t){for(let n=0,r=t.length;n<r;n++)e[n]=t[n]}function nm(e,t){let n=Sp[t];n===void 0&&(n=new Int32Array(t),Sp[t]=n);for(let r=0;r!==t;++r)n[r]=e.allocateTextureUnit();return n}function rm(e,t){let n=this.cache;n[0]!==t&&(e.uniform1f(this.addr,t),n[0]=t)}function im(e,t){let n=this.cache;if(t.x!==void 0)(n[0]!==t.x||n[1]!==t.y)&&(e.uniform2f(this.addr,t.x,t.y),n[0]=t.x,n[1]=t.y);else{if(em(n,t))return;e.uniform2fv(this.addr,t),tm(n,t)}}function am(e,t){let n=this.cache;if(t.x!==void 0)(n[0]!==t.x||n[1]!==t.y||n[2]!==t.z)&&(e.uniform3f(this.addr,t.x,t.y,t.z),n[0]=t.x,n[1]=t.y,n[2]=t.z);else if(t.r!==void 0)(n[0]!==t.r||n[1]!==t.g||n[2]!==t.b)&&(e.uniform3f(this.addr,t.r,t.g,t.b),n[0]=t.r,n[1]=t.g,n[2]=t.b);else{if(em(n,t))return;e.uniform3fv(this.addr,t),tm(n,t)}}function om(e,t){let n=this.cache;if(t.x!==void 0)(n[0]!==t.x||n[1]!==t.y||n[2]!==t.z||n[3]!==t.w)&&(e.uniform4f(this.addr,t.x,t.y,t.z,t.w),n[0]=t.x,n[1]=t.y,n[2]=t.z,n[3]=t.w);else{if(em(n,t))return;e.uniform4fv(this.addr,t),tm(n,t)}}function sm(e,t){let n=this.cache,r=t.elements;if(r===void 0){if(em(n,t))return;e.uniformMatrix2fv(this.addr,!1,t),tm(n,t)}else{if(em(n,r))return;Tp.set(r),e.uniformMatrix2fv(this.addr,!1,Tp),tm(n,r)}}function cm(e,t){let n=this.cache,r=t.elements;if(r===void 0){if(em(n,t))return;e.uniformMatrix3fv(this.addr,!1,t),tm(n,t)}else{if(em(n,r))return;wp.set(r),e.uniformMatrix3fv(this.addr,!1,wp),tm(n,r)}}function lm(e,t){let n=this.cache,r=t.elements;if(r===void 0){if(em(n,t))return;e.uniformMatrix4fv(this.addr,!1,t),tm(n,t)}else{if(em(n,r))return;Cp.set(r),e.uniformMatrix4fv(this.addr,!1,Cp),tm(n,r)}}function um(e,t){let n=this.cache;t=Number(t),n[0]!==t&&(e.uniform1i(this.addr,t),n[0]=t)}function dm(e,t){let n=this.cache;if(t.x!==void 0)(n[0]!==t.x||n[1]!==t.y)&&(e.uniform2i(this.addr,t.x,t.y),n[0]=t.x,n[1]=t.y);else{if(em(n,t))return;e.uniform2iv(this.addr,t),tm(n,t)}}function fm(e,t){let n=this.cache;if(t.x!==void 0)(n[0]!==t.x||n[1]!==t.y||n[2]!==t.z)&&(e.uniform3i(this.addr,t.x,t.y,t.z),n[0]=t.x,n[1]=t.y,n[2]=t.z);else{if(em(n,t))return;e.uniform3iv(this.addr,t),tm(n,t)}}function pm(e,t){let n=this.cache;if(t.x!==void 0)(n[0]!==t.x||n[1]!==t.y||n[2]!==t.z||n[3]!==t.w)&&(e.uniform4i(this.addr,t.x,t.y,t.z,t.w),n[0]=t.x,n[1]=t.y,n[2]=t.z,n[3]=t.w);else{if(em(n,t))return;e.uniform4iv(this.addr,t),tm(n,t)}}function mm(e,t){let n=this.cache;n[0]!==t&&(e.uniform1ui(this.addr,t),n[0]=t)}function hm(e,t){let n=this.cache;if(t.x!==void 0)(n[0]!==t.x||n[1]!==t.y)&&(e.uniform2ui(this.addr,t.x,t.y),n[0]=t.x,n[1]=t.y);else{if(em(n,t))return;e.uniform2uiv(this.addr,t),tm(n,t)}}function gm(e,t){let n=this.cache;if(t.x!==void 0)(n[0]!==t.x||n[1]!==t.y||n[2]!==t.z)&&(e.uniform3ui(this.addr,t.x,t.y,t.z),n[0]=t.x,n[1]=t.y,n[2]=t.z);else{if(em(n,t))return;e.uniform3uiv(this.addr,t),tm(n,t)}}function _m(e,t){let n=this.cache;if(t.x!==void 0)(n[0]!==t.x||n[1]!==t.y||n[2]!==t.z||n[3]!==t.w)&&(e.uniform4ui(this.addr,t.x,t.y,t.z,t.w),n[0]=t.x,n[1]=t.y,n[2]=t.z,n[3]=t.w);else{if(em(n,t))return;e.uniform4uiv(this.addr,t),tm(n,t)}}function vm(e){return e.version===0&&(e.compareFunction=519,e.needsUpdate=!0),e}function ym(e,t,n){let r=this.cache,i=n.allocateTextureUnit(),a;r[0]!==i&&(e.uniform1i(this.addr,i),r[0]=i),a=this.type===e.SAMPLER_2D_SHADOW?vm(gp):hp,n.setTexture2D(t||a,i)}function bm(e,t,n){let r=this.cache,i=n.allocateTextureUnit();r[0]!==i&&(e.uniform1i(this.addr,i),r[0]=i),n.setTexture3D(t||yp,i)}function xm(e,t,n){let r=this.cache,i=n.allocateTextureUnit(),a;r[0]!==i&&(e.uniform1i(this.addr,i),r[0]=i),a=this.type===e.SAMPLER_CUBE_SHADOW?vm(_p):bp,n.setTextureCube(t||a,i)}function Sm(e,t,n){let r=this.cache,i=n.allocateTextureUnit();r[0]!==i&&(e.uniform1i(this.addr,i),r[0]=i),n.setTexture2DArray(t||vp,i)}function Cm(e,t){e.uniform1fv(this.addr,t)}function wm(e,t){let n=Ep(t,this.size,2);e.uniform2fv(this.addr,n)}function Tm(e,t){let n=Ep(t,this.size,3);e.uniform3fv(this.addr,n)}function Em(e,t){let n=Ep(t,this.size,4);e.uniform4fv(this.addr,n)}function eh(e,t){let n=Ep(t,this.size,4);e.uniformMatrix2fv(this.addr,!1,n)}function th(e,t){let n=Ep(t,this.size,9);e.uniformMatrix3fv(this.addr,!1,n)}function nh(e,t){let n=Ep(t,this.size,16);e.uniformMatrix4fv(this.addr,!1,n)}function rh(e,t){e.uniform1iv(this.addr,t)}function ih(e,t){e.uniform2iv(this.addr,t)}function ah(e,t){e.uniform3iv(this.addr,t)}function oh(e,t){e.uniform4iv(this.addr,t)}function sh(e,t){e.uniform1uiv(this.addr,t)}function ch(e,t){e.uniform2uiv(this.addr,t)}function lh(e,t){e.uniform3uiv(this.addr,t)}function uh(e,t){e.uniform4uiv(this.addr,t)}function dh(e,t,n){let r=this.cache,i=t.length,a=nm(n,i),o;em(r,a)||(e.uniform1iv(this.addr,a),tm(r,a)),o=this.type===e.SAMPLER_2D_SHADOW?vm(gp):hp;for(let e=0;e!==i;++e)n.setTexture2D(t[e]||o,a[e])}function fh(e,t,n){let r=this.cache,i=t.length,a=nm(n,i);em(r,a)||(e.uniform1iv(this.addr,a),tm(r,a));for(let e=0;e!==i;++e)n.setTexture3D(t[e]||yp,a[e])}function ph(e,t,n){let r=this.cache,i=t.length,a=nm(n,i),o;em(r,a)||(e.uniform1iv(this.addr,a),tm(r,a)),o=this.type===e.SAMPLER_CUBE_SHADOW?vm(_p):bp;for(let e=0;e!==i;++e)n.setTextureCube(t[e]||o,a[e])}function mh(e,t,n){let r=this.cache,i=t.length,a=nm(n,i);em(r,a)||(e.uniform1iv(this.addr,a),tm(r,a));for(let e=0;e!==i;++e)n.setTexture2DArray(t[e]||vp,a[e])}var hh=class{constructor(e,t,n){this.id=e,this.addr=n,this.cache=[],this.type=t.type,this.setValue=function(e){switch(e){case 5126:return rm;case 35664:return im;case 35665:return am;case 35666:return om;case 35674:return sm;case 35675:return cm;case 35676:return lm;case 5124:case 35670:return um;case 35667:case 35671:return dm;case 35668:case 35672:return fm;case 35669:case 35673:return pm;case 5125:return mm;case 36294:return hm;case 36295:return gm;case 36296:return _m;case 35678:case 36198:case 36298:case 36306:case 35682:return ym;case 35679:case 36299:case 36307:return bm;case 35680:case 36300:case 36308:case 36293:return xm;case 36289:case 36303:case 36311:case 36292:return Sm}}(t.type)}},gh=class{constructor(e,t,n){this.id=e,this.addr=n,this.cache=[],this.type=t.type,this.size=t.size,this.setValue=function(e){switch(e){case 5126:return Cm;case 35664:return wm;case 35665:return Tm;case 35666:return Em;case 35674:return eh;case 35675:return th;case 35676:return nh;case 5124:case 35670:return rh;case 35667:case 35671:return ih;case 35668:case 35672:return ah;case 35669:case 35673:return oh;case 5125:return sh;case 36294:return ch;case 36295:return lh;case 36296:return uh;case 35678:case 36198:case 36298:case 36306:case 35682:return dh;case 35679:case 36299:case 36307:return fh;case 35680:case 36300:case 36308:case 36293:return ph;case 36289:case 36303:case 36311:case 36292:return mh}}(t.type)}},_h=class{constructor(e){this.id=e,this.seq=[],this.map={}}setValue(e,t,n){let r=this.seq;for(let i=0,a=r.length;i!==a;++i){let a=r[i];a.setValue(e,t[a.id],n)}}},vh=/(\w+)(\])?(\[|\.)?/g;function yh(e,t){e.seq.push(t),e.map[t.id]=t}function bh(e,t,n){let r=e.name,i=r.length;for(vh.lastIndex=0;;){let a=vh.exec(r),o=vh.lastIndex,s=a[1],c=a[2]===`]`,l=a[3];if(c&&(s|=0),l===void 0||l===`[`&&o+2===i){yh(n,l===void 0?new hh(s,e,t):new gh(s,e,t));break}{let e=n.map[s];e===void 0&&(e=new _h(s),yh(n,e)),n=e}}}var xh=class{constructor(e,t){this.seq=[],this.map={};let n=e.getProgramParameter(t,e.ACTIVE_UNIFORMS);for(let r=0;r<n;++r){let n=e.getActiveUniform(t,r);bh(n,e.getUniformLocation(t,n.name),this)}let r=[],i=[];for(let t of this.seq)t.type===e.SAMPLER_2D_SHADOW||t.type===e.SAMPLER_CUBE_SHADOW||t.type===e.SAMPLER_2D_ARRAY_SHADOW?r.push(t):i.push(t);r.length>0&&(this.seq=r.concat(i))}setValue(e,t,n,r){let i=this.map[t];i!==void 0&&i.setValue(e,n,r)}setOptional(e,t,n){let r=t[n];r!==void 0&&this.setValue(e,n,r)}static upload(e,t,n,r){for(let i=0,a=t.length;i!==a;++i){let a=t[i],o=n[a.id];o.needsUpdate!==!1&&a.setValue(e,o.value,r)}}static seqWithValue(e,t){let n=[];for(let r=0,i=e.length;r!==i;++r){let i=e[r];i.id in t&&n.push(i)}return n}};function Sh(e,t,n){let r=e.createShader(t);return e.shaderSource(r,n),e.compileShader(r),r}var Ch=37297,wh=0,Th=new q;function Eh(e,t,n){let r=e.getShaderParameter(t,e.COMPILE_STATUS),i=(e.getShaderInfoLog(t)||``).trim();if(r&&i===``)return``;let a=/ERROR: 0:(\d+)/.exec(i);if(a){let r=parseInt(a[1]);return n.toUpperCase()+`

`+i+`

`+function(e,t){let n=e.split(`
`),r=[],i=Math.max(t-6,0),a=Math.min(t+6,n.length);for(let e=i;e<a;e++){let i=e+1;r.push(`${i===t?`>`:` `} ${i}: ${n[e]}`)}return r.join(`
`)}(e.getShaderSource(t),r)}return i}var eg={1:`Linear`,2:`Reinhard`,3:`Cineon`,4:`ACESFilmic`,6:`AgX`,7:`Neutral`,5:`Custom`},tg=new K;function ng(e){return e!==``}function rg(e,t){let n=t.numSpotLightShadows+t.numSpotLightMaps-t.numSpotLightShadowsWithMaps;return e.replace(/NUM_SUN_LIGHTS/g,t.numSunLights).replace(/NUM_DIR_LIGHTS/g,t.numDirLights).replace(/NUM_SPOT_LIGHTS/g,t.numSpotLights).replace(/NUM_SPOT_LIGHT_MAPS/g,t.numSpotLightMaps).replace(/NUM_SPOT_LIGHT_COORDS/g,n).replace(/NUM_RECT_AREA_LIGHTS/g,t.numRectAreaLights).replace(/NUM_POINT_LIGHTS/g,t.numPointLights).replace(/NUM_HEMI_LIGHTS/g,t.numHemiLights).replace(/NUM_SUN_LIGHT_SHADOWS/g,t.numSunLightShadows).replace(/NUM_DIR_LIGHT_SHADOWS/g,t.numDirLightShadows).replace(/NUM_SPOT_LIGHT_SHADOWS_WITH_MAPS/g,t.numSpotLightShadowsWithMaps).replace(/NUM_SPOT_LIGHT_SHADOWS/g,t.numSpotLightShadows).replace(/NUM_POINT_LIGHT_SHADOWS/g,t.numPointLightShadows).replace(/NUM_LIGHT_PROBE_GRIDS/g,t.numLightProbeGrids)}function ig(e,t){return e.replace(/NUM_CLIPPING_PLANES/g,t.numClippingPlanes).replace(/UNION_CLIPPING_PLANES/g,t.numClippingPlanes-t.numClipIntersection)}var ag=/^[ \t]*#include +<([\w\d./]+)>/gm;function og(e){return e.replace(ag,sg)}function sg(e,t){let n=X[t];if(n===void 0)throw Error(`THREE.WebGLProgram: Can not resolve #include <`+t+`>`);return og(n)}var cg=/#pragma unroll_loop_start\s+for\s*\(\s*int\s+i\s*=\s*(\d+)\s*;\s*i\s*<\s*(\d+)\s*;\s*i\s*\+\+\s*\)\s*{([\s\S]+?)}\s+#pragma unroll_loop_end/g;function lg(e){return e.replace(cg,ug)}function ug(e,t,n,r){let i=``;for(let e=parseInt(t);e<parseInt(n);e++)i+=r.replace(/\[\s*i\s*\]/g,`[ `+e+` ]`).replace(/UNROLLED_LOOP_INDEX/g,e);return i}function dg(e){let t=`precision ${e.precision} float;
	precision ${e.precision} int;
	precision ${e.precision} sampler2D;
	precision ${e.precision} samplerCube;
	precision ${e.precision} sampler3D;
	precision ${e.precision} sampler2DArray;
	precision ${e.precision} sampler2DShadow;
	precision ${e.precision} samplerCubeShadow;
	precision ${e.precision} sampler2DArrayShadow;
	precision ${e.precision} isampler2D;
	precision ${e.precision} isampler3D;
	precision ${e.precision} isamplerCube;
	precision ${e.precision} isampler2DArray;
	precision ${e.precision} usampler2D;
	precision ${e.precision} usampler3D;
	precision ${e.precision} usamplerCube;
	precision ${e.precision} usampler2DArray;
	`;return e.precision===`highp`?t+=`
#define HIGH_PRECISION`:e.precision===`mediump`?t+=`
#define MEDIUM_PRECISION`:e.precision===`lowp`&&(t+=`
#define LOW_PRECISION`),t}var fg={1:`SHADOWMAP_TYPE_PCF`,3:`SHADOWMAP_TYPE_VSM`},pg={302:`ENVMAP_MODE_REFRACTION`},mg={0:`ENVMAP_BLENDING_MULTIPLY`,1:`ENVMAP_BLENDING_MIX`,2:`ENVMAP_BLENDING_ADD`};function hg(e,t,n,r){let i=e.getContext(),a=n.defines,o=n.vertexShader,s=n.fragmentShader,c=function(e){return fg[e.shadowMapType]||`SHADOWMAP_TYPE_BASIC`}(n),l=n.envMapPMREM===!0?`ENVMAP_TYPE_PMREM`:`ENVMAP_TYPE_CUBE`,u=n.envMap===!1?`ENVMAP_MODE_REFLECTION`:pg[n.envMapMode]||`ENVMAP_MODE_REFLECTION`,d=n.envMap===!1?`ENVMAP_BLENDING_NONE`:mg[n.combine]||`ENVMAP_BLENDING_NONE`,f=[n.extensionClipCullDistance?`#extension GL_ANGLE_clip_cull_distance : require`:``,n.extensionMultiDraw?`#extension GL_ANGLE_multi_draw : require`:``].filter(ng).join(`
`),p=function(e){let t=[];for(let n in e){let r=e[n];r!==!1&&t.push(`#define `+n+` `+r)}return t.join(`
`)}(a),m=i.createProgram(),h,g,_=n.glslVersion?`#version `+n.glslVersion+`
`:``;n.isRawShaderMaterial?((h=[`#define SHADER_TYPE `+n.shaderType,`#define SHADER_NAME `+n.shaderName,p].filter(ng).join(`
`)).length>0&&(h+=`
`),(g=[`#define SHADER_TYPE `+n.shaderType,`#define SHADER_NAME `+n.shaderName,p].filter(ng).join(`
`)).length>0&&(g+=`
`)):(h=[dg(n),`#define SHADER_TYPE `+n.shaderType,`#define SHADER_NAME `+n.shaderName,p,n.extensionClipCullDistance?`#define USE_CLIP_DISTANCE`:``,n.batching?`#define USE_BATCHING`:``,n.batchingColor?`#define USE_BATCHING_COLOR`:``,n.instancing?`#define USE_INSTANCING`:``,n.instancingColor?`#define USE_INSTANCING_COLOR`:``,n.instancingMorph?`#define USE_INSTANCING_MORPH`:``,n.useFog&&n.fog?`#define USE_FOG`:``,n.useFog&&n.fogExp2?`#define FOG_EXP2`:``,n.map?`#define USE_MAP`:``,n.envMap?`#define USE_ENVMAP`:``,n.envMap?`#define `+u:``,n.lightMap?`#define USE_LIGHTMAP`:``,n.aoMap?`#define USE_AOMAP`:``,n.bumpMap?`#define USE_BUMPMAP`:``,n.normalMap?`#define USE_NORMALMAP`:``,n.normalMapObjectSpace?`#define USE_NORMALMAP_OBJECTSPACE`:``,n.normalMapTangentSpace?`#define USE_NORMALMAP_TANGENTSPACE`:``,n.displacementMap?`#define USE_DISPLACEMENTMAP`:``,n.emissiveMap?`#define USE_EMISSIVEMAP`:``,n.anisotropy?`#define USE_ANISOTROPY`:``,n.anisotropyMap?`#define USE_ANISOTROPYMAP`:``,n.clearcoatMap?`#define USE_CLEARCOATMAP`:``,n.clearcoatRoughnessMap?`#define USE_CLEARCOAT_ROUGHNESSMAP`:``,n.clearcoatNormalMap?`#define USE_CLEARCOAT_NORMALMAP`:``,n.diffuseRoughnessMap?`#define USE_DIFFUSE_ROUGHNESSMAP`:``,n.iridescenceMap?`#define USE_IRIDESCENCEMAP`:``,n.iridescenceThicknessMap?`#define USE_IRIDESCENCE_THICKNESSMAP`:``,n.specularMap?`#define USE_SPECULARMAP`:``,n.specularColorMap?`#define USE_SPECULAR_COLORMAP`:``,n.specularIntensityMap?`#define USE_SPECULAR_INTENSITYMAP`:``,n.roughnessMap?`#define USE_ROUGHNESSMAP`:``,n.metalnessMap?`#define USE_METALNESSMAP`:``,n.alphaMap?`#define USE_ALPHAMAP`:``,n.alphaHash?`#define USE_ALPHAHASH`:``,n.transmission?`#define USE_TRANSMISSION`:``,n.transmissionMap?`#define USE_TRANSMISSIONMAP`:``,n.thicknessMap?`#define USE_THICKNESSMAP`:``,n.sheenColorMap?`#define USE_SHEEN_COLORMAP`:``,n.sheenRoughnessMap?`#define USE_SHEEN_ROUGHNESSMAP`:``,n.mapUv?`#define MAP_UV `+n.mapUv:``,n.alphaMapUv?`#define ALPHAMAP_UV `+n.alphaMapUv:``,n.lightMapUv?`#define LIGHTMAP_UV `+n.lightMapUv:``,n.aoMapUv?`#define AOMAP_UV `+n.aoMapUv:``,n.emissiveMapUv?`#define EMISSIVEMAP_UV `+n.emissiveMapUv:``,n.bumpMapUv?`#define BUMPMAP_UV `+n.bumpMapUv:``,n.normalMapUv?`#define NORMALMAP_UV `+n.normalMapUv:``,n.displacementMapUv?`#define DISPLACEMENTMAP_UV `+n.displacementMapUv:``,n.metalnessMapUv?`#define METALNESSMAP_UV `+n.metalnessMapUv:``,n.roughnessMapUv?`#define ROUGHNESSMAP_UV `+n.roughnessMapUv:``,n.anisotropyMapUv?`#define ANISOTROPYMAP_UV `+n.anisotropyMapUv:``,n.clearcoatMapUv?`#define CLEARCOATMAP_UV `+n.clearcoatMapUv:``,n.clearcoatNormalMapUv?`#define CLEARCOAT_NORMALMAP_UV `+n.clearcoatNormalMapUv:``,n.clearcoatRoughnessMapUv?`#define CLEARCOAT_ROUGHNESSMAP_UV `+n.clearcoatRoughnessMapUv:``,n.diffuseRoughnessMapUv?`#define DIFFUSE_ROUGHNESSMAP_UV `+n.diffuseRoughnessMapUv:``,n.iridescenceMapUv?`#define IRIDESCENCEMAP_UV `+n.iridescenceMapUv:``,n.iridescenceThicknessMapUv?`#define IRIDESCENCE_THICKNESSMAP_UV `+n.iridescenceThicknessMapUv:``,n.sheenColorMapUv?`#define SHEEN_COLORMAP_UV `+n.sheenColorMapUv:``,n.sheenRoughnessMapUv?`#define SHEEN_ROUGHNESSMAP_UV `+n.sheenRoughnessMapUv:``,n.specularMapUv?`#define SPECULARMAP_UV `+n.specularMapUv:``,n.specularColorMapUv?`#define SPECULAR_COLORMAP_UV `+n.specularColorMapUv:``,n.specularIntensityMapUv?`#define SPECULAR_INTENSITYMAP_UV `+n.specularIntensityMapUv:``,n.transmissionMapUv?`#define TRANSMISSIONMAP_UV `+n.transmissionMapUv:``,n.thicknessMapUv?`#define THICKNESSMAP_UV `+n.thicknessMapUv:``,n.vertexTangents&&n.flatShading===!1?`#define USE_TANGENT`:``,n.vertexNormals?`#define HAS_NORMAL`:``,n.vertexColors?`#define USE_COLOR`:``,n.vertexAlphas?`#define USE_COLOR_ALPHA`:``,n.vertexUv1s?`#define USE_UV1`:``,n.vertexUv2s?`#define USE_UV2`:``,n.vertexUv3s?`#define USE_UV3`:``,n.pointsUvs?`#define USE_POINTS_UV`:``,n.flatShading?`#define FLAT_SHADED`:``,n.skinning?`#define USE_SKINNING`:``,n.morphTargets?`#define USE_MORPHTARGETS`:``,n.morphNormals&&n.flatShading===!1?`#define USE_MORPHNORMALS`:``,n.morphColors?`#define USE_MORPHCOLORS`:``,n.morphTargetsCount>0?`#define MORPHTARGETS_TEXTURE_STRIDE `+n.morphTextureStride:``,n.morphTargetsCount>0?`#define MORPHTARGETS_COUNT `+n.morphTargetsCount:``,n.doubleSided?`#define DOUBLE_SIDED`:``,n.flipSided?`#define FLIP_SIDED`:``,n.shadowMapEnabled?`#define USE_SHADOWMAP`:``,n.shadowMapEnabled?`#define `+c:``,n.sizeAttenuation?`#define USE_SIZEATTENUATION`:``,n.logarithmicDepthBuffer?`#define USE_LOGARITHMIC_DEPTH_BUFFER`:``,n.reversedDepthBuffer?`#define USE_REVERSED_DEPTH_BUFFER`:``,`uniform mat4 modelMatrix;`,`uniform mat4 modelViewMatrix;`,`uniform mat4 projectionMatrix;`,`uniform mat4 viewMatrix;`,`uniform mat3 normalMatrix;`,`uniform vec3 cameraPosition;`,`uniform bool isOrthographic;`,`#ifdef USE_INSTANCING`,`	attribute mat4 instanceMatrix;`,`#endif`,`#ifdef USE_INSTANCING_COLOR`,`	attribute vec3 instanceColor;`,`#endif`,`#ifdef USE_INSTANCING_MORPH`,`	uniform sampler2D morphTexture;`,`#endif`,`attribute vec3 position;`,`attribute vec3 normal;`,`attribute vec2 uv;`,`#ifdef USE_UV1`,`	attribute vec2 uv1;`,`#endif`,`#ifdef USE_UV2`,`	attribute vec2 uv2;`,`#endif`,`#ifdef USE_UV3`,`	attribute vec2 uv3;`,`#endif`,`#ifdef USE_TANGENT`,`	attribute vec4 tangent;`,`#endif`,`#if defined( USE_COLOR_ALPHA )`,`	attribute vec4 color;`,`#elif defined( USE_COLOR )`,`	attribute vec3 color;`,`#endif`,`#ifdef USE_SKINNING`,`	attribute vec4 skinIndex;`,`	attribute vec4 skinWeight;`,`#endif`,`
`].filter(ng).join(`
`),g=[dg(n),`#define SHADER_TYPE `+n.shaderType,`#define SHADER_NAME `+n.shaderName,p,n.useFog&&n.fog?`#define USE_FOG`:``,n.useFog&&n.fogExp2?`#define FOG_EXP2`:``,n.alphaToCoverage?`#define ALPHA_TO_COVERAGE`:``,n.map?`#define USE_MAP`:``,n.matcap?`#define USE_MATCAP`:``,n.envMap?`#define USE_ENVMAP`:``,n.envMap?`#define `+l:``,n.envMap?`#define `+u:``,n.envMap?`#define `+d:``,n.envMapPMREM?`#define ENVMAP_MAX_LOD `+n.envMapMaxLod+`.0`:``,n.envMapPMREM?`#define ENVMAP_SIZE `+n.envMapSize+`.0`:``,n.lightMap?`#define USE_LIGHTMAP`:``,n.aoMap?`#define USE_AOMAP`:``,n.bumpMap?`#define USE_BUMPMAP`:``,n.normalMap?`#define USE_NORMALMAP`:``,n.normalMapObjectSpace?`#define USE_NORMALMAP_OBJECTSPACE`:``,n.normalMapTangentSpace?`#define USE_NORMALMAP_TANGENTSPACE`:``,n.packedNormalMap?`#define USE_PACKED_NORMALMAP`:``,n.emissiveMap?`#define USE_EMISSIVEMAP`:``,n.anisotropy?`#define USE_ANISOTROPY`:``,n.anisotropyMap?`#define USE_ANISOTROPYMAP`:``,n.clearcoat?`#define USE_CLEARCOAT`:``,n.clearcoatMap?`#define USE_CLEARCOATMAP`:``,n.clearcoatRoughnessMap?`#define USE_CLEARCOAT_ROUGHNESSMAP`:``,n.clearcoatNormalMap?`#define USE_CLEARCOAT_NORMALMAP`:``,n.diffuseRoughness?`#define USE_DIFFUSE_ROUGHNESS`:``,n.diffuseRoughnessMap?`#define USE_DIFFUSE_ROUGHNESSMAP`:``,n.dispersion?`#define USE_DISPERSION`:``,n.retroreflection?`#define USE_RETROREFLECTION`:``,n.iridescence?`#define USE_IRIDESCENCE`:``,n.iridescenceMap?`#define USE_IRIDESCENCEMAP`:``,n.iridescenceThicknessMap?`#define USE_IRIDESCENCE_THICKNESSMAP`:``,n.specularMap?`#define USE_SPECULARMAP`:``,n.specularColorMap?`#define USE_SPECULAR_COLORMAP`:``,n.specularIntensityMap?`#define USE_SPECULAR_INTENSITYMAP`:``,n.roughnessMap?`#define USE_ROUGHNESSMAP`:``,n.metalnessMap?`#define USE_METALNESSMAP`:``,n.alphaMap?`#define USE_ALPHAMAP`:``,n.alphaTest?`#define USE_ALPHATEST`:``,n.alphaHash?`#define USE_ALPHAHASH`:``,n.sheen?`#define USE_SHEEN`:``,n.sheenColorMap?`#define USE_SHEEN_COLORMAP`:``,n.sheenRoughnessMap?`#define USE_SHEEN_ROUGHNESSMAP`:``,n.transmission?`#define USE_TRANSMISSION`:``,n.transmissionMap?`#define USE_TRANSMISSIONMAP`:``,n.thicknessMap?`#define USE_THICKNESSMAP`:``,n.vertexTangents&&n.flatShading===!1?`#define USE_TANGENT`:``,n.vertexColors||n.instancingColor?`#define USE_COLOR`:``,n.vertexAlphas||n.batchingColor?`#define USE_COLOR_ALPHA`:``,n.vertexUv1s?`#define USE_UV1`:``,n.vertexUv2s?`#define USE_UV2`:``,n.vertexUv3s?`#define USE_UV3`:``,n.pointsUvs?`#define USE_POINTS_UV`:``,n.gradientMap?`#define USE_GRADIENTMAP`:``,n.flatShading?`#define FLAT_SHADED`:``,n.doubleSided?`#define DOUBLE_SIDED`:``,n.flipSided?`#define FLIP_SIDED`:``,n.shadowMapEnabled?`#define USE_SHADOWMAP`:``,n.shadowMapEnabled?`#define `+c:``,n.premultipliedAlpha?`#define PREMULTIPLIED_ALPHA`:``,n.decodeVideoTexture?`#define DECODE_VIDEO_TEXTURE`:``,n.decodeVideoTextureEmissive?`#define DECODE_VIDEO_TEXTURE_EMISSIVE`:``,n.logarithmicDepthBuffer?`#define USE_LOGARITHMIC_DEPTH_BUFFER`:``,n.reversedDepthBuffer?`#define USE_REVERSED_DEPTH_BUFFER`:``,`uniform mat4 viewMatrix;`,`uniform vec3 cameraPosition;`,`uniform bool isOrthographic;`,n.toneMapping===0?``:`#define TONE_MAPPING`,n.toneMapping===0?``:X.tonemapping_pars_fragment,n.toneMapping===0?``:function(e,t){let n=eg[t];return n===void 0?(H(`WebGLProgram: Unsupported toneMapping:`,t),`vec3 toneMapping( vec3 color ) { return LinearToneMapping( color ); }`):`vec3 toneMapping( vec3 color ) { return `+n+`ToneMapping( color ); }`}(`toneMapping`,n.toneMapping),n.dithering?`#define DITHERING`:``,n.opaque?`#define OPAQUE`:``,X.colorspace_pars_fragment,function(e,t){let n=function(e){J._getMatrix(Th,J.workingColorSpace,e);let t=`mat3( ${Th.elements.map(e=>e.toFixed(4))} )`;switch(J.getTransfer(e)){case dr:return[t,`LinearTransferOETF`];case fr:return[t,`sRGBTransferOETF`];default:return H(`WebGLProgram: Unsupported color space: `,e),[t,`LinearTransferOETF`]}}(t);return[`vec4 ${e}( vec4 value ) {`,`	return ${n[1]}( vec4( ${n[0]} * value.rgb, value.a ) );`,`}`].join(`
`)}(`linearToOutputTexel`,n.outputColorSpace),(J.getLuminanceCoefficients(tg),[`float luminance( const in vec3 rgb ) {`,`	const vec3 weights = vec3( ${tg.x.toFixed(4)}, ${tg.y.toFixed(4)}, ${tg.z.toFixed(4)} );`,`	return dot( weights, rgb );`,`}`].join(`
`)),n.useDepthPacking?`#define DEPTH_PACKING `+n.depthPacking:``,`
`].filter(ng).join(`
`)),o=og(o),o=rg(o,n),o=ig(o,n),s=og(s),s=rg(s,n),s=ig(s,n),o=lg(o),s=lg(s),n.isRawShaderMaterial!==!0&&(_=`#version 300 es
`,h=[f,`#define attribute in`,`#define varying out`,`#define texture2D texture`].join(`
`)+`
`+h,g=[`#define varying in`,n.glslVersion===`300 es`?``:`layout(location = 0) out highp vec4 pc_fragColor;`,n.glslVersion===`300 es`?``:`#define gl_FragColor pc_fragColor`,`#define gl_FragDepthEXT gl_FragDepth`,`#define texture2D texture`,`#define textureCube texture`,`#define texture2DProj textureProj`,`#define texture2DLodEXT textureLod`,`#define texture2DProjLodEXT textureProjLod`,`#define textureCubeLodEXT textureLod`,`#define texture2DGradEXT textureGrad`,`#define texture2DProjGradEXT textureProjGrad`,`#define textureCubeGradEXT textureGrad`].join(`
`)+`
`+g);let v=_+h+o,y=_+g+s,b=Sh(i,i.VERTEX_SHADER,v),x=Sh(i,i.FRAGMENT_SHADER,y);i.attachShader(m,b),i.attachShader(m,x),n.index0AttributeName===void 0?n.hasPositionAttribute===!0&&i.bindAttribLocation(m,0,`position`):i.bindAttribLocation(m,0,n.index0AttributeName),i.linkProgram(m);function S(t){if(e.debug.checkShaderErrors){let n=i.getProgramInfoLog(m)||``,r=i.getShaderInfoLog(b)||``,a=i.getShaderInfoLog(x)||``,o=n.trim(),s=r.trim(),c=a.trim(),l=!0,u=!0;if(i.getProgramParameter(m,i.LINK_STATUS)===!1){if(l=!1,typeof e.debug.onShaderError==`function`)e.debug.onShaderError(i,m,b,x);else{let e=Eh(i,b,`vertex`),n=Eh(i,x,`fragment`);U(`WebGLProgram: Shader Error `+i.getError()+` - VALIDATE_STATUS `+i.getProgramParameter(m,i.VALIDATE_STATUS)+`

Material Name: `+t.name+`
Material Type: `+t.type+`

Program Info Log: `+o+`
`+e+`
`+n)}}else o===``?(s===``||c===``)&&(u=!1):H(`WebGLProgram: Program Info Log:`,o);u&&(t.diagnostics={runnable:l,programLog:o,vertexShader:{log:s,prefix:h},fragmentShader:{log:c,prefix:g}})}i.deleteShader(b),i.deleteShader(x),C=new xh(i,m),w=function(e,t){let n={},r=e.getProgramParameter(t,e.ACTIVE_ATTRIBUTES);for(let i=0;i<r;i++){let r=e.getActiveAttrib(t,i),a=r.name,o=1;r.type===e.FLOAT_MAT2&&(o=2),r.type===e.FLOAT_MAT3&&(o=3),r.type===e.FLOAT_MAT4&&(o=4),n[a]={type:r.type,location:e.getAttribLocation(t,a),locationSize:o}}return n}(i,m)}let C;this.getUniforms=function(){return C===void 0&&S(this),C};let w;this.getAttributes=function(){return w===void 0&&S(this),w};let T=n.rendererExtensionParallelShaderCompile===!1;return this.isReady=function(){return T===!1&&(T=i.getProgramParameter(m,Ch)),T},this.destroy=function(){r.releaseStatesOfProgram(this),i.deleteProgram(m),this.program=void 0},this.type=n.shaderType,this.name=n.shaderName,this.id=wh++,this.cacheKey=t,this.usedTimes=1,this.program=m,this.vertexShader=b,this.fragmentShader=x,this}var gg=0,_g=class{constructor(){this.shaderCache=new Map,this.materialCache=new Map}update(e,t,n){let r=this._getShaderCacheForMaterial(e);return r.has(t)===!1&&(r.add(t),t.usedTimes++),r.has(n)===!1&&(r.add(n),n.usedTimes++),this}remove(e){let t=this.materialCache.get(e);for(let e of t)e.usedTimes--,e.usedTimes===0&&this.shaderCache.delete(e.code);return this.materialCache.delete(e),this}getVertexShaderStage(e){return this._getShaderStage(e.vertexShader)}getFragmentShaderStage(e){return this._getShaderStage(e.fragmentShader)}dispose(){this.shaderCache.clear(),this.materialCache.clear()}_getShaderCacheForMaterial(e){let t=this.materialCache,n=t.get(e);return n===void 0&&(n=new Set,t.set(e,n)),n}_getShaderStage(e){let t=this.shaderCache,n=t.get(e);return n===void 0&&(n=new vg(e),t.set(e,n)),n}},vg=class{constructor(e){this.id=gg++,this.code=e,this.usedTimes=0}};function yg(e,t,n,r,i,a){let o=new ua,s=new _g,c=new Set,l=[],u=new Map,d=r.logarithmicDepthBuffer,f={MeshDepthMaterial:`depth`,MeshDistanceMaterial:`distance`,MeshNormalMaterial:`normal`,MeshBasicMaterial:`basic`,MeshLambertMaterial:`lambert`,MeshPhongMaterial:`phong`,MeshToonMaterial:`toon`,MeshStandardMaterial:`physical`,MeshPhysicalMaterial:`physical`,MeshMatcapMaterial:`matcap`,LineBasicMaterial:`basic`,LineDashedMaterial:`dashed`,PointsMaterial:`points`,ShadowMaterial:`shadow`,SpriteMaterial:`sprite`};function p(e){return c.add(e),e===0?`uv`:`uv${e}`}return{getParameters:function(i,o,l,u,m,h){var g;let _=u.fog,v=m.geometry,y=i.isMeshStandardMaterial||i.isMeshLambertMaterial||i.isMeshPhongMaterial?u.environment:null,b=i.isMeshStandardMaterial||i.isMeshLambertMaterial&&!i.envMap||i.isMeshPhongMaterial&&!i.envMap,x=t.get(i.envMap||y,b),S=f[i.type],C=r.precision;i.precision!==null&&(C=r.getMaxPrecision(i.precision))!==i.precision&&H(`WebGLProgram.getParameters:`,i.precision,`not supported, using`,C,`instead.`);let w=v.morphAttributes.position||v.morphAttributes.normal||v.morphAttributes.color,T=w===void 0?0:w.length,E=0,D,O,k,A;if(v.morphAttributes.position!==void 0&&(E=1),v.morphAttributes.normal!==void 0&&(E=2),v.morphAttributes.color!==void 0&&(E=3),S){let e=hf[S];D=e.vertexShader,O=e.fragmentShader}else{D=i.vertexShader,O=i.fragmentShader;let e=s.getVertexShaderStage(i),t=s.getFragmentShaderStage(i);s.update(i,e,t),k=e.id,A=t.id}let j=e.getRenderTarget(),M=e.state.buffers.depth.getReversed(),N=m.isInstancedMesh===!0,ee=m.isBatchedMesh===!0,P=!!i.map,te=!!i.matcap,F=!!x,ne=F&&x.isPMREMTexture===!0,re=!!i.aoMap,ie=!!i.lightMap,I=!!i.bumpMap&&i.wireframe===!1,L=!!i.normalMap,ae=!!i.displacementMap,oe=!!i.emissiveMap,se=!!i.metalnessMap,ce=!!i.roughnessMap,le=i.anisotropy>0,ue=i.clearcoat>0,de=i.diffuseRoughness>0,fe=i.dispersion>0,pe=i.retroreflectivity>0,me=i.iridescence>0,he=i.sheen>0,ge=i.transmission>0,_e=le&&!!i.anisotropyMap,ve=ue&&!!i.clearcoatMap,ye=ue&&!!i.clearcoatNormalMap,be=ue&&!!i.clearcoatRoughnessMap,xe=de&&!!i.diffuseRoughnessMap,R=me&&!!i.iridescenceMap,Se=me&&!!i.iridescenceThicknessMap,Ce=he&&!!i.sheenColorMap,we=he&&!!i.sheenRoughnessMap,Te=!!i.specularMap,Ee=!!i.specularColorMap,et=!!i.specularIntensityMap,tt=ge&&!!i.transmissionMap,z=ge&&!!i.thicknessMap,nt=!!i.gradientMap,rt=!!i.alphaMap,it=i.alphaTest>0,at=!!i.alphaHash,ot=!!i.extensions,st=0;i.toneMapped&&(j===null||j.isXRRenderTarget===!0)&&(st=e.toneMapping);let B=ne?x.isCompressedCubeTexture?x.image[0].mipmaps:x.mipmaps:null,V={shaderID:S,shaderType:i.type,shaderName:i.name,vertexShader:D,fragmentShader:O,defines:i.defines,customVertexShaderID:k,customFragmentShaderID:A,isRawShaderMaterial:i.isRawShaderMaterial===!0,glslVersion:i.glslVersion,precision:C,batching:ee,batchingColor:ee&&m._colorsTexture!==null,instancing:N,instancingColor:N&&m.instanceColor!==null,instancingMorph:N&&m.morphTexture!==null,outputColorSpace:j===null?e.outputColorSpace:j.isXRRenderTarget===!0?j.texture.colorSpace:J.workingColorSpace,alphaToCoverage:!!i.alphaToCoverage,map:P,matcap:te,envMap:F,envMapMode:F&&x.mapping,envMapPMREM:ne,envMapMaxLod:ne?B.length-1:null,envMapSize:ne?B[0].width:null,aoMap:re,lightMap:ie,bumpMap:I,normalMap:L,displacementMap:ae,emissiveMap:oe,normalMapObjectSpace:L&&i.normalMapType===1,normalMapTangentSpace:L&&i.normalMapType===0,packedNormalMap:L&&i.normalMapType===0&&((g=i.normalMap.format)===1030||g===37490||g===36285),metalnessMap:se,roughnessMap:ce,anisotropy:le,anisotropyMap:_e,clearcoat:ue,clearcoatMap:ve,clearcoatNormalMap:ye,clearcoatRoughnessMap:be,diffuseRoughness:de,diffuseRoughnessMap:xe,dispersion:fe,retroreflection:pe,iridescence:me,iridescenceMap:R,iridescenceThicknessMap:Se,sheen:he,sheenColorMap:Ce,sheenRoughnessMap:we,specularMap:Te,specularColorMap:Ee,specularIntensityMap:et,transmission:ge,transmissionMap:tt,thicknessMap:z,gradientMap:nt,opaque:i.transparent===!1&&i.blending===1&&i.alphaToCoverage===!1,alphaMap:rt,alphaTest:it,alphaHash:at,combine:i.combine,mapUv:P&&p(i.map.channel),aoMapUv:re&&p(i.aoMap.channel),lightMapUv:ie&&p(i.lightMap.channel),bumpMapUv:I&&p(i.bumpMap.channel),normalMapUv:L&&p(i.normalMap.channel),displacementMapUv:ae&&p(i.displacementMap.channel),emissiveMapUv:oe&&p(i.emissiveMap.channel),metalnessMapUv:se&&p(i.metalnessMap.channel),roughnessMapUv:ce&&p(i.roughnessMap.channel),anisotropyMapUv:_e&&p(i.anisotropyMap.channel),clearcoatMapUv:ve&&p(i.clearcoatMap.channel),clearcoatNormalMapUv:ye&&p(i.clearcoatNormalMap.channel),clearcoatRoughnessMapUv:be&&p(i.clearcoatRoughnessMap.channel),diffuseRoughnessMapUv:xe&&p(i.diffuseRoughnessMap.channel),iridescenceMapUv:R&&p(i.iridescenceMap.channel),iridescenceThicknessMapUv:Se&&p(i.iridescenceThicknessMap.channel),sheenColorMapUv:Ce&&p(i.sheenColorMap.channel),sheenRoughnessMapUv:we&&p(i.sheenRoughnessMap.channel),specularMapUv:Te&&p(i.specularMap.channel),specularColorMapUv:Ee&&p(i.specularColorMap.channel),specularIntensityMapUv:et&&p(i.specularIntensityMap.channel),transmissionMapUv:tt&&p(i.transmissionMap.channel),thicknessMapUv:z&&p(i.thicknessMap.channel),alphaMapUv:rt&&p(i.alphaMap.channel),vertexTangents:!!v.attributes.tangent&&(L||le),vertexNormals:!!v.attributes.normal,vertexColors:i.vertexColors,vertexAlphas:i.vertexColors===!0&&!!v.attributes.color&&v.attributes.color.itemSize===4,pointsUvs:m.isPoints===!0&&!!v.attributes.uv&&(P||rt),fog:!!_,useFog:i.fog===!0,fogExp2:!!_&&_.isFogExp2,flatShading:i.wireframe===!1&&(i.flatShading===!0||v.attributes.normal===void 0&&L===!1&&(i.isMeshLambertMaterial||i.isMeshPhongMaterial||i.isMeshStandardMaterial||i.isMeshPhysicalMaterial)),sizeAttenuation:i.sizeAttenuation===!0,logarithmicDepthBuffer:d,reversedDepthBuffer:M,skinning:m.isSkinnedMesh===!0,hasPositionAttribute:v.attributes.position!==void 0,morphTargets:v.morphAttributes.position!==void 0,morphNormals:v.morphAttributes.normal!==void 0,morphColors:v.morphAttributes.color!==void 0,morphTargetsCount:T,morphTextureStride:E,numSunLights:o.sun.length,numDirLights:o.directional.length,numPointLights:o.point.length,numSpotLights:o.spot.length,numSpotLightMaps:o.spotLightMap.length,numRectAreaLights:o.rectArea.length,numHemiLights:o.hemi.length,numSunLightShadows:o.sunShadowMap.length,numDirLightShadows:o.directionalShadowMap.length,numPointLightShadows:o.pointShadowMap.length,numSpotLightShadows:o.spotShadowMap.length,numSpotLightShadowsWithMaps:o.numSpotLightShadowsWithMaps,numLightProbeGrids:h.filter(e=>e.texture!==null).length,numClippingPlanes:a.numPlanes,numClipIntersection:a.numIntersection,dithering:i.dithering,shadowMapEnabled:e.shadowMap.enabled&&l.length>0,shadowMapType:e.shadowMap.type,toneMapping:st,decodeVideoTexture:P&&i.map.isVideoTexture===!0&&J.getTransfer(i.map.colorSpace)===`srgb`,decodeVideoTextureEmissive:oe&&i.emissiveMap.isVideoTexture===!0&&J.getTransfer(i.emissiveMap.colorSpace)===`srgb`,premultipliedAlpha:i.premultipliedAlpha,doubleSided:i.side===2,flipSided:i.side===1,useDepthPacking:i.depthPacking>=0,depthPacking:i.depthPacking||0,index0AttributeName:i.index0AttributeName,extensionClipCullDistance:ot&&i.extensions.clipCullDistance===!0&&n.has(`WEBGL_clip_cull_distance`),extensionMultiDraw:(ot&&i.extensions.multiDraw===!0||ee)&&n.has(`WEBGL_multi_draw`),rendererExtensionParallelShaderCompile:n.has(`KHR_parallel_shader_compile`),customProgramCacheKey:i.customProgramCacheKey()};return V.vertexUv1s=c.has(1),V.vertexUv2s=c.has(2),V.vertexUv3s=c.has(3),c.clear(),V},getProgramCacheKey:function(e){let t=[];if(e.shaderID?t.push(e.shaderID):(t.push(e.customVertexShaderID),t.push(e.customFragmentShaderID)),e.defines!==void 0)for(let n in e.defines)t.push(n),t.push(e.defines[n]);return e.isRawShaderMaterial===!1&&(t.push(e.precision),t.push(e.outputColorSpace),t.push(e.envMapMode),t.push(e.envMapPMREM),t.push(e.envMapMaxLod),t.push(e.envMapSize),t.push(e.mapUv),t.push(e.alphaMapUv),t.push(e.lightMapUv),t.push(e.aoMapUv),t.push(e.bumpMapUv),t.push(e.normalMapUv),t.push(e.displacementMapUv),t.push(e.emissiveMapUv),t.push(e.metalnessMapUv),t.push(e.roughnessMapUv),t.push(e.anisotropyMapUv),t.push(e.clearcoatMapUv),t.push(e.clearcoatNormalMapUv),t.push(e.clearcoatRoughnessMapUv),t.push(e.diffuseRoughnessMapUv),t.push(e.iridescenceMapUv),t.push(e.iridescenceThicknessMapUv),t.push(e.sheenColorMapUv),t.push(e.sheenRoughnessMapUv),t.push(e.specularMapUv),t.push(e.specularColorMapUv),t.push(e.specularIntensityMapUv),t.push(e.transmissionMapUv),t.push(e.thicknessMapUv),t.push(e.combine),t.push(e.fogExp2),t.push(e.sizeAttenuation),t.push(e.morphTargetsCount),t.push(e.numSunLights),t.push(e.numDirLights),t.push(e.numPointLights),t.push(e.numSpotLights),t.push(e.numSpotLightMaps),t.push(e.numHemiLights),t.push(e.numRectAreaLights),t.push(e.numSunLightShadows),t.push(e.numDirLightShadows),t.push(e.numPointLightShadows),t.push(e.numSpotLightShadows),t.push(e.numSpotLightShadowsWithMaps),t.push(e.numLightProbeGrids),t.push(e.shadowMapType),t.push(e.toneMapping),t.push(e.numClippingPlanes),t.push(e.numClipIntersection),t.push(e.depthPacking),o.disableAll(),e.instancing&&o.enable(0),e.instancingColor&&o.enable(1),e.instancingMorph&&o.enable(2),e.matcap&&o.enable(3),e.envMap&&o.enable(4),e.normalMapObjectSpace&&o.enable(5),e.normalMapTangentSpace&&o.enable(6),e.clearcoat&&o.enable(7),e.iridescence&&o.enable(8),e.alphaTest&&o.enable(9),e.vertexColors&&o.enable(10),e.vertexAlphas&&o.enable(11),e.vertexUv1s&&o.enable(12),e.vertexUv2s&&o.enable(13),e.vertexUv3s&&o.enable(14),e.vertexTangents&&o.enable(15),e.anisotropy&&o.enable(16),e.alphaHash&&o.enable(17),e.batching&&o.enable(18),e.dispersion&&o.enable(19),e.retroreflection&&o.enable(24),e.diffuseRoughness&&o.enable(25),e.batchingColor&&o.enable(20),e.gradientMap&&o.enable(21),e.packedNormalMap&&o.enable(22),e.vertexNormals&&o.enable(23),t.push(o.mask),o.disableAll(),e.fog&&o.enable(0),e.useFog&&o.enable(1),e.flatShading&&o.enable(2),e.logarithmicDepthBuffer&&o.enable(3),e.reversedDepthBuffer&&o.enable(4),e.skinning&&o.enable(5),e.morphTargets&&o.enable(6),e.morphNormals&&o.enable(7),e.morphColors&&o.enable(8),e.premultipliedAlpha&&o.enable(9),e.shadowMapEnabled&&o.enable(10),e.doubleSided&&o.enable(11),e.flipSided&&o.enable(12),e.useDepthPacking&&o.enable(13),e.dithering&&o.enable(14),e.transmission&&o.enable(15),e.sheen&&o.enable(16),e.opaque&&o.enable(17),e.pointsUvs&&o.enable(18),e.decodeVideoTexture&&o.enable(19),e.decodeVideoTextureEmissive&&o.enable(20),e.alphaToCoverage&&o.enable(21),e.numLightProbeGrids>0&&o.enable(22),e.hasPositionAttribute&&o.enable(23),t.push(o.mask)),t.push(e.customProgramCacheKey),t.join()},getUniforms:function(e){let t=f[e.type],n;if(t){let e=hf[t];n=iu.clone(e.uniforms)}else n=e.uniforms;return n},acquireProgram:function(t,n){let r=u.get(n);return r===void 0?(r=new hg(e,n,t,i),l.push(r),u.set(n,r)):++r.usedTimes,r},releaseProgram:function(e){if(--e.usedTimes===0){let t=l.indexOf(e);l[t]=l[l.length-1],l.pop(),u.delete(e.cacheKey),e.destroy()}},releaseShaderCache:function(e){s.remove(e)},programs:l,dispose:function(){s.dispose()}}}function bg(){let e=new WeakMap;return{has:function(t){return e.has(t)},get:function(t){let n=e.get(t);return n===void 0&&(n={},e.set(t,n)),n},remove:function(t){e.delete(t)},update:function(t,n,r){e.get(t)[n]=r},dispose:function(){e=new WeakMap}}}function xg(e,t){return e.groupOrder===t.groupOrder?e.renderOrder===t.renderOrder?e.material.id===t.material.id?e.materialVariant===t.materialVariant?e.z===t.z?e.id-t.id:e.z-t.z:e.materialVariant-t.materialVariant:e.material.id-t.material.id:e.renderOrder-t.renderOrder:e.groupOrder-t.groupOrder}function Sg(e,t){return e.groupOrder===t.groupOrder?e.renderOrder===t.renderOrder?e.z===t.z?e.id-t.id:t.z-e.z:e.renderOrder-t.renderOrder:e.groupOrder-t.groupOrder}function Cg(){let e=[],t=0,n=[],r=[],i=[];function a(e){let t=0;return e.isInstancedMesh&&(t+=2),e.isSkinnedMesh&&(t+=1),t}function o(n,r,i,o,s,c){let l=e[t];return l===void 0?(l={id:n.id,object:n,geometry:r,material:i,materialVariant:a(n),groupOrder:o,renderOrder:n.renderOrder,z:s,group:c},e[t]=l):(l.id=n.id,l.object=n,l.geometry=r,l.material=i,l.materialVariant=a(n),l.groupOrder=o,l.renderOrder=n.renderOrder,l.z=s,l.group=c),t++,l}return{opaque:n,transmissive:r,transparent:i,init:function(){t=0,n.length=0,r.length=0,i.length=0},push:function(e,t,a,s,c,l,u){u.reversedDepth===!0&&(c=-c);let d=o(e,t,a,s,c,l);a.transmission>0?r.push(d):a.transparent===!0?i.push(d):n.push(d)},unshift:function(e,t,a,s,c,l){let u=o(e,t,a,s,c,l);a.transmission>0?r.unshift(u):a.transparent===!0?i.unshift(u):n.unshift(u)},finish:function(){for(let n=t,r=e.length;n<r;n++){let t=e[n];if(t.id===null)break;t.id=null,t.object=null,t.geometry=null,t.material=null,t.group=null}},sort:function(e,t){n.length>1&&n.sort(e||xg),r.length>1&&r.sort(t||Sg),i.length>1&&i.sort(t||Sg)}}}function wg(){let e=new WeakMap;return{get:function(t,n){let r=e.get(t),i;return r===void 0?(i=new Cg,e.set(t,[i])):n>=r.length?(i=new Cg,r.push(i)):i=r[n],i},dispose:function(){e=new WeakMap}}}function Tg(){let e={};return{get:function(t){if(e[t.id]!==void 0)return e[t.id];let n;switch(t.type){case`SunLight`:case`DirectionalLight`:n={direction:new K,color:new Y};break;case`SpotLight`:n={position:new K,direction:new K,color:new Y,distance:0,coneCos:0,penumbraCos:0,decay:0};break;case`PointLight`:n={position:new K,color:new Y,distance:0,decay:0};break;case`HemisphereLight`:n={direction:new K,skyColor:new Y,groundColor:new Y};break;case`RectAreaLight`:n={color:new Y,position:new K,halfWidth:new K,halfHeight:new K}}return e[t.id]=n,n}}}var Eg=0;function e_(e,t){return(t.castShadow?2:0)-(e.castShadow?2:0)+ +!!t.map-!!e.map}function t_(e){let t=new Tg,n=function(){let e={};return{get:function(t){if(e[t.id]!==void 0)return e[t.id];let n;switch(t.type){case`SunLight`:case`DirectionalLight`:case`SpotLight`:n={shadowIntensity:1,shadowBias:0,shadowNormalBias:0,shadowRadius:1,shadowMapSize:new G};break;case`PointLight`:n={shadowIntensity:1,shadowBias:0,shadowNormalBias:0,shadowRadius:1,shadowMapSize:new G,shadowCameraNear:1,shadowCameraFar:1e3}}return e[t.id]=n,n}}}(),r={version:0,hash:{sunLength:-1,directionalLength:-1,pointLength:-1,spotLength:-1,rectAreaLength:-1,hemiLength:-1,numSunShadows:-1,numDirectionalShadows:-1,numPointShadows:-1,numSpotShadows:-1,numSpotMaps:-1},ambient:[0,0,0],sun:[],sunShadow:[],sunShadowMap:[],sunShadowMatrix:[],sunShadowCascade:[],directional:[],directionalShadow:[],directionalShadowMap:[],directionalShadowMatrix:[],spot:[],spotLightMap:[],spotShadow:[],spotShadowMap:[],spotLightMatrix:[],rectArea:[],rectAreaLTC1:null,rectAreaLTC2:null,point:[],pointShadow:[],pointShadowMap:[],pointShadowMatrix:[],hemi:[],numSpotLightShadowsWithMaps:0},i=new K,a=new Ei,o=new Ei;return{setup:function(i){let a=0,o=0,s=0,c=0,l=0,u=0,d=0,f=0,p=0,m=0,h=0,g=0,_=0,v=0,y=0,b=0;i.sort(e_);for(let e=0,x=i.length;e<x;e++){let x=i[e],S=x.color,C=x.intensity,w=x.distance,T=null;if(x.shadow&&x.shadow.map&&(T=x.shadow.map.texture.format===1030?x.shadow.map.texture:x.shadow.map.depthTexture||x.shadow.map.texture),x.isAmbientLight)a+=S.r*C,o+=S.g*C,s+=S.b*C;else if(x.isSunLight){let e=t.get(x);if(e.color.copy(x.color).multiplyScalar(x.intensity),x.castShadow){let e=x.shadow,t=n.get(x);t.shadowIntensity=e.intensity,t.shadowBias=e.bias,t.shadowNormalBias=e.normalBias,t.shadowRadius=e.radius,t.shadowMapSize.copy(e.mapSize).multiply(e.getFrameExtents()),r.sunShadow[l]=t,r.sunShadowMap[l]=T;let i=e.getViewportCount();for(let t=0;t<i;t++)r.sunShadowMatrix[u+t]=e.getMatrix(t),r.sunShadowCascade[u+t]=e._cascadeData[t];u+=i,l++}r.sun[c]=e,c++}else if(x.isDirectionalLight){let e=t.get(x);if(e.color.copy(x.color).multiplyScalar(x.intensity),x.castShadow){let e=x.shadow,t=n.get(x);t.shadowIntensity=e.intensity,t.shadowBias=e.bias,t.shadowNormalBias=e.normalBias,t.shadowRadius=e.radius,t.shadowMapSize=e.mapSize,r.directionalShadow[d]=t,r.directionalShadowMap[d]=T,r.directionalShadowMatrix[d]=x.shadow.matrix,g++}r.directional[d]=e,d++}else if(x.isSpotLight){let e=t.get(x);e.position.setFromMatrixPosition(x.matrixWorld),e.color.copy(S).multiplyScalar(C),e.distance=w,e.coneCos=Math.cos(x.angle),e.penumbraCos=Math.cos(x.angle*(1-x.penumbra)),e.decay=x.decay,r.spot[p]=e;let i=x.shadow;if(x.map&&(r.spotLightMap[y]=x.map,y++,i.updateMatrices(x),x.castShadow&&b++),r.spotLightMatrix[p]=i.matrix,x.castShadow){let e=n.get(x);e.shadowIntensity=i.intensity,e.shadowBias=i.bias,e.shadowNormalBias=i.normalBias,e.shadowRadius=i.radius,e.shadowMapSize=i.mapSize,r.spotShadow[p]=e,r.spotShadowMap[p]=T,v++}p++}else if(x.isRectAreaLight){let e=t.get(x);e.color.copy(S).multiplyScalar(C),e.halfWidth.set(x.width*.5,0,0),e.halfHeight.set(0,x.height*.5,0),r.rectArea[m]=e,m++}else if(x.isPointLight){let e=t.get(x);if(e.color.copy(x.color).multiplyScalar(x.intensity),e.distance=x.distance,e.decay=x.decay,x.castShadow){let e=x.shadow,t=n.get(x);t.shadowIntensity=e.intensity,t.shadowBias=e.bias,t.shadowNormalBias=e.normalBias,t.shadowRadius=e.radius,t.shadowMapSize=e.mapSize,t.shadowCameraNear=e.camera.near,t.shadowCameraFar=e.camera.far,r.pointShadow[f]=t,r.pointShadowMap[f]=T,r.pointShadowMatrix[f]=x.shadow.matrix,_++}r.point[f]=e,f++}else if(x.isHemisphereLight){let e=t.get(x);e.skyColor.copy(x.color).multiplyScalar(C),e.groundColor.copy(x.groundColor).multiplyScalar(C),r.hemi[h]=e,h++}}m>0&&(e.has(`OES_texture_float_linear`)===!0?(r.rectAreaLTC1=Z.LTC_FLOAT_1,r.rectAreaLTC2=Z.LTC_FLOAT_2):(r.rectAreaLTC1=Z.LTC_HALF_1,r.rectAreaLTC2=Z.LTC_HALF_2)),r.ambient[0]=a,r.ambient[1]=o,r.ambient[2]=s;let x=r.hash;(x.sunLength!==c||x.directionalLength!==d||x.pointLength!==f||x.spotLength!==p||x.rectAreaLength!==m||x.hemiLength!==h||x.numSunShadows!==l||x.numDirectionalShadows!==g||x.numPointShadows!==_||x.numSpotShadows!==v||x.numSpotMaps!==y)&&(r.sun.length=c,r.directional.length=d,r.spot.length=p,r.rectArea.length=m,r.point.length=f,r.hemi.length=h,r.sunShadow.length=l,r.sunShadowMap.length=l,r.sunShadowMatrix.length=u,r.sunShadowCascade.length=u,r.directionalShadow.length=g,r.directionalShadowMap.length=g,r.directionalShadowMatrix.length=g,r.pointShadow.length=_,r.pointShadowMap.length=_,r.pointShadowMatrix.length=_,r.spotShadow.length=v,r.spotShadowMap.length=v,r.spotLightMatrix.length=v+y-b,r.spotLightMap.length=y,r.numSpotLightShadowsWithMaps=b,x.sunLength=c,x.directionalLength=d,x.pointLength=f,x.spotLength=p,x.rectAreaLength=m,x.hemiLength=h,x.numSunShadows=l,x.numDirectionalShadows=g,x.numPointShadows=_,x.numSpotShadows=v,x.numSpotMaps=y,r.version=Eg++)},setupView:function(e,t){let n=0,s=0,c=0,l=0,u=0,d=0,f=t.matrixWorldInverse;for(let t=0,p=e.length;t<p;t++){let p=e[t];if(p.isSunLight){let e=r.sun[n];e.direction.setFromMatrixPosition(p.matrixWorld),e.direction.transformDirection(f),n++}else if(p.isDirectionalLight){let e=r.directional[s];e.direction.setFromMatrixPosition(p.matrixWorld),i.setFromMatrixPosition(p.target.matrixWorld),e.direction.sub(i),e.direction.transformDirection(f),s++}else if(p.isSpotLight){let e=r.spot[l];e.position.setFromMatrixPosition(p.matrixWorld),e.position.applyMatrix4(f),e.direction.setFromMatrixPosition(p.matrixWorld),i.setFromMatrixPosition(p.target.matrixWorld),e.direction.sub(i),e.direction.transformDirection(f),l++}else if(p.isRectAreaLight){let e=r.rectArea[u];e.position.setFromMatrixPosition(p.matrixWorld),e.position.applyMatrix4(f),o.identity(),a.copy(p.matrixWorld),a.premultiply(f),o.extractRotation(a),e.halfWidth.set(p.width*.5,0,0),e.halfHeight.set(0,p.height*.5,0),e.halfWidth.applyMatrix4(o),e.halfHeight.applyMatrix4(o),u++}else if(p.isPointLight){let e=r.point[c];e.position.setFromMatrixPosition(p.matrixWorld),e.position.applyMatrix4(f),c++}else if(p.isHemisphereLight){let e=r.hemi[d];e.direction.setFromMatrixPosition(p.matrixWorld),e.direction.transformDirection(f),d++}}},state:r}}function n_(e){let t=new t_(e),n=[],r=[],i=[],a={lightsArray:n,shadowsArray:r,lightProbeGridArray:i,camera:null,lights:t,transmissionRenderTarget:{},textureUnits:0};return{init:function(e){a.camera=e,n.length=0,r.length=0,i.length=0},state:a,setupLights:function(){t.setup(n),i.sort((e,t)=>e.priority-t.priority||e.id-t.id)},setupLightsView:function(e){t.setupView(n,e)},pushLight:function(e){e.isLightProbeGrid?i.push(e):n.push(e)},pushShadow:function(e){r.push(e)}}}function r_(e){let t=new WeakMap;return{get:function(n,r=0){let i=t.get(n),a;return i===void 0?(a=new n_(e),t.set(n,[a])):r>=i.length?(a=new n_(e),i.push(a)):a=i[r],a},dispose:function(){t=new WeakMap}}}var i_=`void main() {
	gl_Position = vec4( position, 1.0 );
}`,a_=`uniform sampler2D shadow_pass;
uniform vec2 resolution;
uniform float radius;
void main() {
	const float samples = float( VSM_SAMPLES );
	float mean = 0.0;
	float squared_mean = 0.0;
	float uvStride = samples <= 1.0 ? 0.0 : 2.0 / ( samples - 1.0 );
	float uvStart = samples <= 1.0 ? 0.0 : - 1.0;
	for ( float i = 0.0; i < samples; i ++ ) {
		float uvOffset = uvStart + i * uvStride;
		#ifdef HORIZONTAL_PASS
			vec2 distribution = textureLod( shadow_pass, ( gl_FragCoord.xy + vec2( uvOffset, 0.0 ) * radius ) / resolution, 0.0 ).rg;
			mean += distribution.x;
			squared_mean += distribution.y * distribution.y + distribution.x * distribution.x;
		#else
			float depth = textureLod( shadow_pass, ( gl_FragCoord.xy + vec2( 0.0, uvOffset ) * radius ) / resolution, 0.0 ).r;
			mean += depth;
			squared_mean += depth * depth;
		#endif
	}
	mean = mean / samples;
	squared_mean = squared_mean / samples;
	float std_dev = sqrt( max( 0.0, squared_mean - mean * mean ) );
	gl_FragColor = vec4( mean, std_dev, 0.0, 1.0 );
}`,o_=[new K(1,0,0),new K(-1,0,0),new K(0,1,0),new K(0,-1,0),new K(0,0,1),new K(0,0,-1)],s_=[new K(0,-1,0),new K(0,-1,0),new K(0,0,1),new K(0,0,-1),new K(0,-1,0),new K(0,-1,0)],c_=new Ei,l_=new K,u_=new K;function d_(e,t,n){let r=new vl,i=new G,a=new G,o=new xi,s=new lu,c=new uu,l={},u=n.maxTextureSize,d={0:1,1:0,2:2},f=new su({defines:{VSM_SAMPLES:8},uniforms:{shadow_pass:{value:null},resolution:{value:new G},radius:{value:4}},vertexShader:i_,fragmentShader:a_}),p=f.clone();p.defines.HORIZONTAL_PASS=1;let m=new cc;m.setAttribute(`position`,new vs(new Float32Array([-1,-1,.5,3,-1,.5,-1,3,.5]),3));let h=new dl(m,f),g=this;this.enabled=!1,this.autoUpdate=!0,this.needsUpdate=!1,this.type=1;let _=this.type;this.render=function(t,n,s){if(g.enabled===!1||g.autoUpdate===!1&&g.needsUpdate===!1||t.length===0)return;this.type===2&&(H(`WebGLShadowMap: PCFSoftShadowMap has been removed. Using PCFShadowMap instead.`),this.type=1);let c=e.getRenderTarget(),l=e.getActiveCubeFace(),d=e.getActiveMipmapLevel(),f=e.state;f.setBlending(0),f.buffers.depth.getReversed()===!0?f.buffers.color.setClear(0,0,0,0):f.buffers.color.setClear(1,1,1,1),f.buffers.depth.setTest(!0),f.setScissorTest(!1);let p=_!==this.type;p&&n.traverse(function(e){e.material&&(Array.isArray(e.material)?e.material.forEach(e=>e.needsUpdate=!0):e.material.needsUpdate=!0)});for(let c=0,l=t.length;c<l;c++){let l=t[c],d=l.shadow;if(d===void 0){H(`WebGLShadowMap:`,l,`has no shadow.`);continue}if(d.autoUpdate===!1&&d.needsUpdate===!1)continue;i.copy(d.mapSize);let m=d.getFrameExtents();i.multiply(m),a.copy(d.mapSize),(i.x>u||i.y>u)&&(i.x>u&&(a.x=Math.floor(u/m.x),i.x=a.x*m.x,d.mapSize.x=a.x),i.y>u&&(a.y=Math.floor(u/m.y),i.y=a.y*m.y,d.mapSize.y=a.y));let h=e.state.buffers.depth.getReversed();if(d.camera._reversedDepth=h,d.map===null||p===!0){if(d.map!==null&&(d.map.depthTexture!==null&&(d.map.depthTexture.dispose(),d.map.depthTexture=null),d.map.dispose()),this.type===3){if(l.isPointLight){H(`WebGLShadowMap: VSM shadow maps are not supported for PointLights. Use PCF or BasicShadowMap instead.`);continue}d.map=new Ci(i.x,i.y,{format:ht,type:it,minFilter:Se,magFilter:Se,generateMipmaps:!1}),d.map.texture.name=l.name+`.shadowMap`,d.map.depthTexture=new Sl(i.x,i.y,rt),d.map.depthTexture.name=l.name+`.shadowMapDepth`,d.map.depthTexture.format=dt,d.map.depthTexture.compareFunction=null,d.map.depthTexture.minFilter=be,d.map.depthTexture.magFilter=be}else l.isPointLight?(d.map=new af(i.x),d.map.depthTexture=new Cl(i.x,nt)):(d.map=new Ci(i.x,i.y),d.map.depthTexture=new Sl(i.x,i.y,nt)),d.map.depthTexture.name=l.name+`.shadowMap`,d.map.depthTexture.format=dt,this.type===1?(d.map.depthTexture.compareFunction=h?518:515,d.map.depthTexture.minFilter=Se,d.map.depthTexture.magFilter=Se):(d.map.depthTexture.compareFunction=null,d.map.depthTexture.minFilter=be,d.map.depthTexture.magFilter=be);d.camera.updateProjectionMatrix()}d.map.isWebGLCubeRenderTarget!==!0&&(d.map.width!==i.x||d.map.height!==i.y)&&d.map.setSize(i.x,i.y);let g=d.map.isWebGLCubeRenderTarget?6:d.getViewportCount();l.isPointLight!==!0&&d.updateMatrices(l,s);let _=d.camera.layers.mask&0xfffffffe?d.camera.layers:s.layers;for(let t=0;t<g;t++){let i=d.getCamera(t);if(l.isPointLight){let e=d.camera,n=d.matrix,r=l.distance||e.far;r!==e.far&&(e.far=r,e.updateProjectionMatrix()),l_.setFromMatrixPosition(l.matrixWorld),e.position.copy(l_),u_.copy(e.position),u_.add(o_[t]),e.up.copy(s_[t]),e.lookAt(u_),e.updateMatrixWorld(),n.makeTranslation(-l_.x,-l_.y,-l_.z),c_.multiplyMatrices(e.projectionMatrix,e.matrixWorldInverse),d._frustum.setFromProjectionMatrix(c_,e.coordinateSystem,e.reversedDepth)}if(d.map.isWebGLCubeRenderTarget)e.setRenderTarget(d.map,t),e.clear();else{t===0&&(e.setRenderTarget(d.map),e.clear());let n=d.getViewport(t);o.set(a.x*n.x,a.y*n.y,a.x*n.z,a.y*n.w),f.viewport(o)}r=d.getFrustum(t),b(n,s,i,l,_,this.type)}d.isPointLightShadow!==!0&&this.type===3&&v(d,s),d.needsUpdate=!1}_=this.type,g.needsUpdate=!1,e.setRenderTarget(c,l,d)};function v(n,r){let a=t.update(h);f.defines.VSM_SAMPLES!==n.blurSamples&&(f.defines.VSM_SAMPLES=n.blurSamples,p.defines.VSM_SAMPLES=n.blurSamples,f.needsUpdate=!0,p.needsUpdate=!0),n.mapPass===null?n.mapPass=new Ci(i.x,i.y,{format:ht,type:it}):(n.mapPass.width!==n.map.width||n.mapPass.height!==n.map.height)&&n.mapPass.setSize(n.map.width,n.map.height),f.uniforms.shadow_pass.value=n.map.depthTexture,f.uniforms.resolution.value.set(n.map.width,n.map.height),f.uniforms.radius.value=n.radius,e.setRenderTarget(n.mapPass),e.clear(),e.renderBufferDirect(r,null,a,f,h,null),p.uniforms.shadow_pass.value=n.mapPass.texture,p.uniforms.resolution.value.set(n.map.width,n.map.height),p.uniforms.radius.value=n.radius,e.setRenderTarget(n.map),e.clear(),e.renderBufferDirect(r,null,a,p,h,null)}function y(t,n,r,i){let a=null,o=r.isPointLight===!0?t.customDistanceMaterial:t.customDepthMaterial;if(o!==void 0)a=o;else if(a=r.isPointLight===!0?c:s,e.localClippingEnabled&&n.clipShadows===!0&&Array.isArray(n.clippingPlanes)&&n.clippingPlanes.length!==0||n.displacementMap&&n.displacementScale!==0||n.alphaMap&&n.alphaTest>0||n.map&&n.alphaTest>0||n.alphaToCoverage===!0){let e=a.uuid,t=n.uuid,r=l[e];r===void 0&&(r={},l[e]=r);let i=r[t];i===void 0&&(i=a.clone(),r[t]=i,n.addEventListener(`dispose`,x)),a=i}if(a.visible=n.visible,a.wireframe=n.wireframe,i===3?a.side=n.shadowSide===null?n.side:n.shadowSide:a.side=n.shadowSide===null?d[n.side]:n.shadowSide,a.alphaMap=n.alphaMap,a.alphaTest=n.alphaToCoverage===!0?.5:n.alphaTest,a.map=n.map,a.clipShadows=n.clipShadows,a.clippingPlanes=n.clippingPlanes,a.clipIntersection=n.clipIntersection,a.displacementMap=n.displacementMap,a.displacementScale=n.displacementScale,a.displacementBias=n.displacementBias,a.wireframeLinewidth=n.wireframeLinewidth,a.linewidth=n.linewidth,r.isPointLight===!0&&a.isMeshDistanceMaterial===!0){let t=e.properties.get(a);t.light=r}return a}function b(n,i,a,o,s,c){if(n.visible===!1)return;if(n.layers.test(s)&&(n.isMesh||n.isLine||n.isPoints)&&(n.castShadow||n.receiveShadow&&c===3)&&(!n.frustumCulled||n.intersectsFrustum(r))){n.modelViewMatrix.multiplyMatrices(a.matrixWorldInverse,n.matrixWorld);let r=t.update(n),s=n.material;if(Array.isArray(s)){let t=r.groups;for(let l=0,u=t.length;l<u;l++){let u=t[l],d=s[u.materialIndex];if(d&&d.visible){let t=y(n,d,o,c);n.onBeforeShadow(e,n,i,a,r,t,u),e.renderBufferDirect(a,null,r,t,n,u),n.onAfterShadow(e,n,i,a,r,t,u)}}}else if(s.visible){let t=y(n,s,o,c);n.onBeforeShadow(e,n,i,a,r,t,null),e.renderBufferDirect(a,null,r,t,n,null),n.onAfterShadow(e,n,i,a,r,t,null)}}let l=n.children;for(let e=0,t=l.length;e<t;e++)b(l[e],i,a,o,s,c)}function x(e){e.target.removeEventListener(`dispose`,x);for(let t in l){let n=l[t],r=e.target.uuid;r in n&&(n[r].dispose(),delete n[r])}}}function f_(e,t){let n=new function(){let t=!1,n=new xi,r=null,i=new xi(0,0,0,0);return{setMask:function(n){r!==n&&!t&&(e.colorMask(n,n,n,n),r=n)},setLocked:function(e){t=e},setClear:function(t,r,a,o,s){s===!0&&(t*=o,r*=o,a*=o),n.set(t,r,a,o),i.equals(n)===!1&&(e.clearColor(t,r,a,o),i.copy(n))},reset:function(){t=!1,r=null,i.set(-1,0,0,0)}}},r=new function(){let n=!1,r=!1,i=null,a=null,o=null;return{setReversed:function(e){if(r!==e){let n=t.get(`EXT_clip_control`);e?n.clipControlEXT(n.LOWER_LEFT_EXT,n.ZERO_TO_ONE_EXT):n.clipControlEXT(n.LOWER_LEFT_EXT,n.NEGATIVE_ONE_TO_ONE_EXT),r=e;let i=o;o=null,this.setClear(i)}},getReversed:function(){return r},setTest:function(t){t?I(e.DEPTH_TEST):L(e.DEPTH_TEST)},setMask:function(t){i!==t&&!n&&(e.depthMask(t),i=t)},setFunc:function(t){if(r&&(t=Cr[t]),a!==t){switch(t){case 0:e.depthFunc(e.NEVER);break;case 1:e.depthFunc(e.ALWAYS);break;case 2:e.depthFunc(e.LESS);break;case 3:e.depthFunc(e.LEQUAL);break;case 4:e.depthFunc(e.EQUAL);break;case 5:e.depthFunc(e.GEQUAL);break;case 6:e.depthFunc(e.GREATER);break;case 7:e.depthFunc(e.NOTEQUAL);break;default:e.depthFunc(e.LEQUAL)}a=t}},setLocked:function(e){n=e},setClear:function(t){o!==t&&(o=t,r&&(t=1-t),e.clearDepth(t))},reset:function(){n=!1,i=null,a=null,o=null,r=!1}}},i=new function(){let t=!1,n=null,r=null,i=null,a=null,o=null,s=null,c=null,l=null;return{setTest:function(n){t||(n?I(e.STENCIL_TEST):L(e.STENCIL_TEST))},setMask:function(r){n!==r&&!t&&(e.stencilMask(r),n=r)},setFunc:function(t,n,o){(r!==t||i!==n||a!==o)&&(e.stencilFunc(t,n,o),r=t,i=n,a=o)},setOp:function(t,n,r){(o!==t||s!==n||c!==r)&&(e.stencilOp(t,n,r),o=t,s=n,c=r)},setLocked:function(e){t=e},setClear:function(t){l!==t&&(e.clearStencil(t),l=t)},reset:function(){t=!1,n=null,r=null,i=null,a=null,o=null,s=null,c=null,l=null}}},a={},o=new WeakMap,s={},c={},l={},u=new WeakMap,d=[],f=null,p=!1,m=null,h=null,g=null,_=null,v=null,y=null,b=null,x=new Y(0,0,0),S=0,C=!1,w=null,T=null,E=null,D=null,O=null,k=e.getParameter(e.MAX_COMBINED_TEXTURE_IMAGE_UNITS),A=!1,j=0,M=e.getParameter(e.VERSION);M.indexOf(`WebGL`)===-1?M.indexOf(`OpenGL ES`)!==-1&&(j=parseFloat(/^OpenGL ES (\d)/.exec(M)[1]),A=j>=2):(j=parseFloat(/^WebGL (\d)/.exec(M)[1]),A=j>=1);let N=null,ee={},P=e.getParameter(e.SCISSOR_BOX),te=e.getParameter(e.VIEWPORT),F=new xi().fromArray(P),ne=new xi().fromArray(te);function re(t,n,r,i){let a=new Uint8Array(4),o=e.createTexture();e.bindTexture(t,o),e.texParameteri(t,e.TEXTURE_MIN_FILTER,e.NEAREST),e.texParameteri(t,e.TEXTURE_MAG_FILTER,e.NEAREST);for(let o=0;o<r;o++)t===e.TEXTURE_3D||t===e.TEXTURE_2D_ARRAY?e.texImage3D(n,0,e.RGBA,1,1,i,0,e.RGBA,e.UNSIGNED_BYTE,a):e.texImage2D(n+o,0,e.RGBA,1,1,0,e.RGBA,e.UNSIGNED_BYTE,a);return o}let ie={};ie[e.TEXTURE_2D]=re(e.TEXTURE_2D,e.TEXTURE_2D,1),ie[e.TEXTURE_CUBE_MAP]=re(e.TEXTURE_CUBE_MAP,e.TEXTURE_CUBE_MAP_POSITIVE_X,6),ie[e.TEXTURE_2D_ARRAY]=re(e.TEXTURE_2D_ARRAY,e.TEXTURE_2D_ARRAY,1,1),ie[e.TEXTURE_3D]=re(e.TEXTURE_3D,e.TEXTURE_3D,1,1),n.setClear(0,0,0,1),r.setClear(1),i.setClear(0),I(e.DEPTH_TEST),r.setFunc(3),ce(!1),le(1),I(e.CULL_FACE),se(0);function I(t){s[t]!==!0&&(e.enable(t),s[t]=!0)}function L(t){s[t]!==!1&&(e.disable(t),s[t]=!1)}let ae={100:e.FUNC_ADD,101:e.FUNC_SUBTRACT,102:e.FUNC_REVERSE_SUBTRACT};ae[103]=e.MIN,ae[104]=e.MAX;let oe={200:e.ZERO,201:e.ONE,202:e.SRC_COLOR,204:e.SRC_ALPHA,210:e.SRC_ALPHA_SATURATE,208:e.DST_COLOR,206:e.DST_ALPHA,203:e.ONE_MINUS_SRC_COLOR,205:e.ONE_MINUS_SRC_ALPHA,209:e.ONE_MINUS_DST_COLOR,207:e.ONE_MINUS_DST_ALPHA,211:e.CONSTANT_COLOR,212:e.ONE_MINUS_CONSTANT_COLOR,213:e.CONSTANT_ALPHA,214:e.ONE_MINUS_CONSTANT_ALPHA};function se(t,n,r,i,a,o,s,c,l,u){if(t===0)p===!0&&(L(e.BLEND),p=!1);else if(p===!1&&(I(e.BLEND),p=!0),t!==5){if(t!==m||u!==C){if((h!==100||v!==100)&&(e.blendEquation(e.FUNC_ADD),h=100,v=100),u)switch(t){case 1:e.blendFuncSeparate(e.ONE,e.ONE_MINUS_SRC_ALPHA,e.ONE,e.ONE_MINUS_SRC_ALPHA);break;case 2:e.blendFunc(e.ONE,e.ONE);break;case 3:e.blendFuncSeparate(e.ZERO,e.ONE_MINUS_SRC_COLOR,e.ZERO,e.ONE);break;case 4:e.blendFuncSeparate(e.DST_COLOR,e.ONE_MINUS_SRC_ALPHA,e.ZERO,e.ONE);break;default:U(`WebGLState: Invalid blending: `,t)}else switch(t){case 1:e.blendFuncSeparate(e.SRC_ALPHA,e.ONE_MINUS_SRC_ALPHA,e.ONE,e.ONE_MINUS_SRC_ALPHA);break;case 2:e.blendFuncSeparate(e.SRC_ALPHA,e.ONE,e.ONE,e.ONE);break;case 3:U(`WebGLState: SubtractiveBlending requires material.premultipliedAlpha = true`);break;case 4:U(`WebGLState: MultiplyBlending requires material.premultipliedAlpha = true`);break;default:U(`WebGLState: Invalid blending: `,t)}g=null,_=null,y=null,b=null,x.set(0,0,0),S=0,m=t,C=u}}else a||=n,o||=r,s||=i,(n!==h||a!==v)&&(e.blendEquationSeparate(ae[n],ae[a]),h=n,v=a),(r!==g||i!==_||o!==y||s!==b)&&(e.blendFuncSeparate(oe[r],oe[i],oe[o],oe[s]),g=r,_=i,y=o,b=s),(c.equals(x)===!1||l!==S)&&(e.blendColor(c.r,c.g,c.b,l),x.copy(c),S=l),m=t,C=!1}function ce(t){w!==t&&(t?e.frontFace(e.CW):e.frontFace(e.CCW),w=t)}function le(t){t===0?L(e.CULL_FACE):(I(e.CULL_FACE),t!==T&&(t===1?e.cullFace(e.BACK):t===2?e.cullFace(e.FRONT):e.cullFace(e.FRONT_AND_BACK))),T=t}function ue(t,n,i){t?(I(e.POLYGON_OFFSET_FILL),(D!==n||O!==i)&&(D=n,O=i,r.getReversed()&&(n=-n,i=-i),e.polygonOffset(n,i))):L(e.POLYGON_OFFSET_FILL)}return{buffers:{color:n,depth:r,stencil:i},enable:I,disable:L,bindFramebuffer:function(t,n){return t===e.FRAMEBUFFER?l[e.DRAW_FRAMEBUFFER]===n&&l[e.READ_FRAMEBUFFER]===n?!1:(e.bindFramebuffer(e.FRAMEBUFFER,n),l[e.DRAW_FRAMEBUFFER]=n,l[e.READ_FRAMEBUFFER]=n,!0):l[t]!==n&&(e.bindFramebuffer(t,n),l[t]=n,!0)},getBoundFramebuffer:function(t){return t===e.FRAMEBUFFER&&(t=e.DRAW_FRAMEBUFFER),l[t]||null},drawBuffers:function(t,n){let r=d,i=!1;if(t){(r=u.get(n))===void 0&&(r=[],u.set(n,r));let a=t.textures;if(r.length!==a.length||r[0]!==e.COLOR_ATTACHMENT0){for(let t=0,n=a.length;t<n;t++)r[t]=e.COLOR_ATTACHMENT0+t;r.length=a.length,i=!0}}else r[0]!==e.BACK&&(r[0]=e.BACK,i=!0);i&&e.drawBuffers(r)},useProgram:function(t){return f!==t&&(e.useProgram(t),f=t,!0)},setBlending:se,setMaterial:function(t,a){t.side===2?L(e.CULL_FACE):I(e.CULL_FACE);let o=t.side===1;a&&(o=!o),ce(o),t.blending===1&&t.transparent===!1?se(0):se(t.blending,t.blendEquation,t.blendSrc,t.blendDst,t.blendEquationAlpha,t.blendSrcAlpha,t.blendDstAlpha,t.blendColor,t.blendAlpha,t.premultipliedAlpha),r.setFunc(t.depthFunc),r.setTest(t.depthTest),r.setMask(t.depthWrite),n.setMask(t.colorWrite);let s=t.stencilWrite;i.setTest(s),s&&(i.setMask(t.stencilWriteMask),i.setFunc(t.stencilFunc,t.stencilRef,t.stencilFuncMask),i.setOp(t.stencilFail,t.stencilZFail,t.stencilZPass)),ue(t.polygonOffset,t.polygonOffsetFactor,t.polygonOffsetUnits),t.alphaToCoverage===!0?I(e.SAMPLE_ALPHA_TO_COVERAGE):L(e.SAMPLE_ALPHA_TO_COVERAGE)},setFlipSided:ce,setCullFace:le,setLineWidth:function(t){t!==E&&(A&&e.lineWidth(t),E=t)},setPolygonOffset:ue,setScissorTest:function(t){t?I(e.SCISSOR_TEST):L(e.SCISSOR_TEST)},activeTexture:function(t){t===void 0&&(t=e.TEXTURE0+k-1),N!==t&&(e.activeTexture(t),N=t)},bindTexture:function(t,n,r){r===void 0&&(r=N===null?e.TEXTURE0+k-1:N);let i=ee[r];i===void 0&&(i={type:void 0,texture:void 0},ee[r]=i),(i.type!==t||i.texture!==n)&&(N!==r&&(e.activeTexture(r),N=r),e.bindTexture(t,n||ie[t]),i.type=t,i.texture=n)},unbindTexture:function(){let t=ee[N];t!==void 0&&t.type!==void 0&&(e.bindTexture(t.type,null),t.type=void 0,t.texture=void 0)},compressedTexImage2D:function(){try{e.compressedTexImage2D(...arguments)}catch(e){U(`WebGLState:`,e)}},compressedTexImage3D:function(){try{e.compressedTexImage3D(...arguments)}catch(e){U(`WebGLState:`,e)}},texImage2D:function(){try{e.texImage2D(...arguments)}catch(e){U(`WebGLState:`,e)}},texImage3D:function(){try{e.texImage3D(...arguments)}catch(e){U(`WebGLState:`,e)}},pixelStorei:function(t,n){c[t]!==n&&(e.pixelStorei(t,n),c[t]=n)},getParameter:function(t){return c[t]===void 0?e.getParameter(t):c[t]},updateUBOMapping:function(t,n){let r=o.get(n);r===void 0&&(r=new WeakMap,o.set(n,r));let i=r.get(t);i===void 0&&(i=e.getUniformBlockIndex(n,t.name),e.uniformBlockBinding(n,i,i),r.set(t,i))},uniformBlockBinding:function(t,n,r){let i=o.get(n).get(t);a[i]!==r&&(e.bindBufferBase(e.UNIFORM_BUFFER,i,r),a[i]=r)},texStorage2D:function(){try{e.texStorage2D(...arguments)}catch(e){U(`WebGLState:`,e)}},texStorage3D:function(){try{e.texStorage3D(...arguments)}catch(e){U(`WebGLState:`,e)}},texSubImage2D:function(){try{e.texSubImage2D(...arguments)}catch(e){U(`WebGLState:`,e)}},texSubImage3D:function(){try{e.texSubImage3D(...arguments)}catch(e){U(`WebGLState:`,e)}},compressedTexSubImage2D:function(){try{e.compressedTexSubImage2D(...arguments)}catch(e){U(`WebGLState:`,e)}},compressedTexSubImage3D:function(){try{e.compressedTexSubImage3D(...arguments)}catch(e){U(`WebGLState:`,e)}},scissor:function(t){F.equals(t)===!1&&(e.scissor(t.x,t.y,t.z,t.w),F.copy(t))},viewport:function(t){ne.equals(t)===!1&&(e.viewport(t.x,t.y,t.z,t.w),ne.copy(t))},reset:function(){e.disable(e.BLEND),e.disable(e.CULL_FACE),e.disable(e.DEPTH_TEST),e.disable(e.POLYGON_OFFSET_FILL),e.disable(e.SCISSOR_TEST),e.disable(e.STENCIL_TEST),e.disable(e.SAMPLE_ALPHA_TO_COVERAGE),e.blendEquation(e.FUNC_ADD),e.blendFunc(e.ONE,e.ZERO),e.blendFuncSeparate(e.ONE,e.ZERO,e.ONE,e.ZERO),e.blendColor(0,0,0,0),e.colorMask(!0,!0,!0,!0),e.clearColor(0,0,0,0),e.depthMask(!0),e.depthFunc(e.LESS),r.setReversed(!1),e.clearDepth(1),e.stencilMask(0xffffffff),e.stencilFunc(e.ALWAYS,0,0xffffffff),e.stencilOp(e.KEEP,e.KEEP,e.KEEP),e.clearStencil(0),e.cullFace(e.BACK),e.frontFace(e.CCW),e.polygonOffset(0,0),e.activeTexture(e.TEXTURE0),e.bindFramebuffer(e.FRAMEBUFFER,null),e.bindFramebuffer(e.DRAW_FRAMEBUFFER,null),e.bindFramebuffer(e.READ_FRAMEBUFFER,null),e.useProgram(null),e.lineWidth(1),e.scissor(0,0,e.canvas.width,e.canvas.height),e.viewport(0,0,e.canvas.width,e.canvas.height),e.pixelStorei(e.PACK_ALIGNMENT,4),e.pixelStorei(e.UNPACK_ALIGNMENT,4),e.pixelStorei(e.UNPACK_FLIP_Y_WEBGL,!1),e.pixelStorei(e.UNPACK_PREMULTIPLY_ALPHA_WEBGL,!1),e.pixelStorei(e.UNPACK_COLORSPACE_CONVERSION_WEBGL,e.BROWSER_DEFAULT_WEBGL),e.pixelStorei(e.PACK_ROW_LENGTH,0),e.pixelStorei(e.PACK_SKIP_PIXELS,0),e.pixelStorei(e.PACK_SKIP_ROWS,0),e.pixelStorei(e.UNPACK_ROW_LENGTH,0),e.pixelStorei(e.UNPACK_IMAGE_HEIGHT,0),e.pixelStorei(e.UNPACK_SKIP_PIXELS,0),e.pixelStorei(e.UNPACK_SKIP_ROWS,0),e.pixelStorei(e.UNPACK_SKIP_IMAGES,0),s={},c={},N=null,ee={},l={},a={},u=new WeakMap,d=[],f=null,p=!1,m=null,h=null,g=null,_=null,v=null,y=null,b=null,x=new Y(0,0,0),S=0,C=!1,w=null,T=null,E=null,D=null,O=null,F.set(0,0,e.canvas.width,e.canvas.height),ne.set(0,0,e.canvas.width,e.canvas.height),n.reset(),r.reset(),i.reset()}}}function p_(e,t,n,r,i,a,o){let s=t.has(`WEBGL_multisampled_render_to_texture`)?t.get(`WEBGL_multisampled_render_to_texture`):null,c=typeof navigator>`u`?!1:/OculusBrowser/g.test(navigator.userAgent),l=new G,u=new WeakMap,d=new Set,f,p=new WeakMap,m=new Set,h=new FinalizationRegistry(e=>m.delete(e)),g=!1;try{g=typeof OffscreenCanvas<`u`&&new OffscreenCanvas(1,1).getContext(`2d`)!==null}catch{}function _(e,t){return g?new OffscreenCanvas(e,t):vr(`canvas`)}function v(e,t,n){let r=1,i=fe(e);if((i.width>n||i.height>n)&&(r=n/Math.max(i.width,i.height)),r<1){if(typeof HTMLImageElement<`u`&&e instanceof HTMLImageElement||typeof HTMLCanvasElement<`u`&&e instanceof HTMLCanvasElement||typeof ImageBitmap<`u`&&e instanceof ImageBitmap||typeof VideoFrame<`u`&&e instanceof VideoFrame){let n=Math.floor(r*i.width),a=Math.floor(r*i.height);f===void 0&&(f=_(n,a));let o=t?_(n,a):f;return o.width=n,o.height=a,o.getContext(`2d`).drawImage(e,0,0,n,a),H(`WebGLRenderer: Texture has been resized from (`+i.width+`x`+i.height+`) to (`+n+`x`+a+`).`),o}return`data`in e&&H(`WebGLRenderer: Image in DataTexture is too big (`+i.width+`x`+i.height+`).`),e}return e}function y(e){return e.type===1015&&(t.has(`OES_texture_float_linear`)===!1||t.has(`EXT_color_buffer_float`)===!1)?!1:e.generateMipmaps}function b(t){e.generateMipmap(t)}function x(t){return t.isWebGLCubeRenderTarget?e.TEXTURE_CUBE_MAP:t.isWebGL3DRenderTarget?e.TEXTURE_3D:t.isWebGLArrayRenderTarget||t.isCompressedArrayTexture?e.TEXTURE_2D_ARRAY:e.TEXTURE_2D}function S(n,r,i,a,o,s=!1){if(n!==null){if(e[n]!==void 0)return e[n];H(`WebGLRenderer: Attempt to use non-existing WebGL internal format '`+n+`'`)}let c;a&&((c=t.get(`EXT_texture_norm16`))||H(`WebGLRenderer: Unable to use normalized textures without EXT_texture_norm16 extension`));let l=r;if(r===e.RED&&(i===e.FLOAT&&(l=e.R32F),i===e.HALF_FLOAT&&(l=e.R16F),i===e.UNSIGNED_BYTE&&(l=e.R8),i===e.UNSIGNED_SHORT&&c&&(l=c.R16_EXT),i===e.SHORT&&c&&(l=c.R16_SNORM_EXT)),r===e.RED_INTEGER&&(i===e.UNSIGNED_BYTE&&(l=e.R8UI),i===e.UNSIGNED_SHORT&&(l=e.R16UI),i===e.UNSIGNED_INT&&(l=e.R32UI),i===e.BYTE&&(l=e.R8I),i===e.SHORT&&(l=e.R16I),i===e.INT&&(l=e.R32I)),r===e.RG&&(i===e.FLOAT&&(l=e.RG32F),i===e.HALF_FLOAT&&(l=e.RG16F),i===e.UNSIGNED_BYTE&&(l=e.RG8),i===e.UNSIGNED_SHORT&&c&&(l=c.RG16_EXT),i===e.SHORT&&c&&(l=c.RG16_SNORM_EXT)),r===e.RG_INTEGER&&(i===e.UNSIGNED_BYTE&&(l=e.RG8UI),i===e.UNSIGNED_SHORT&&(l=e.RG16UI),i===e.UNSIGNED_INT&&(l=e.RG32UI),i===e.BYTE&&(l=e.RG8I),i===e.SHORT&&(l=e.RG16I),i===e.INT&&(l=e.RG32I)),r===e.RGB_INTEGER&&(i===e.UNSIGNED_BYTE&&(l=e.RGB8UI),i===e.UNSIGNED_SHORT&&(l=e.RGB16UI),i===e.UNSIGNED_INT&&(l=e.RGB32UI),i===e.BYTE&&(l=e.RGB8I),i===e.SHORT&&(l=e.RGB16I),i===e.INT&&(l=e.RGB32I)),r===e.RGBA_INTEGER&&(i===e.UNSIGNED_BYTE&&(l=e.RGBA8UI),i===e.UNSIGNED_SHORT&&(l=e.RGBA16UI),i===e.UNSIGNED_INT&&(l=e.RGBA32UI),i===e.BYTE&&(l=e.RGBA8I),i===e.SHORT&&(l=e.RGBA16I),i===e.INT&&(l=e.RGBA32I)),r===e.RGB&&(i===e.UNSIGNED_SHORT&&c&&(l=c.RGB16_EXT),i===e.SHORT&&c&&(l=c.RGB16_SNORM_EXT),i===e.UNSIGNED_INT_5_9_9_9_REV&&(l=e.RGB9_E5),i===e.UNSIGNED_INT_10F_11F_11F_REV&&(l=e.R11F_G11F_B10F)),r===e.RGBA){let t=s?dr:J.getTransfer(o);i===e.FLOAT&&(l=e.RGBA32F),i===e.HALF_FLOAT&&(l=e.RGBA16F),i===e.UNSIGNED_BYTE&&(l=t===`srgb`?e.SRGB8_ALPHA8:e.RGBA8),i===e.UNSIGNED_SHORT&&c&&(l=c.RGBA16_EXT),i===e.SHORT&&c&&(l=c.RGBA16_SNORM_EXT),i===e.UNSIGNED_SHORT_4_4_4_4&&(l=e.RGBA4),i===e.UNSIGNED_SHORT_5_5_5_1&&(l=e.RGB5_A1)}return(l===e.R16F||l===e.R32F||l===e.RG16F||l===e.RG32F||l===e.RGBA16F||l===e.RGBA32F)&&t.get(`EXT_color_buffer_float`),l}function C(t,n){let r;return t?n===null||n===1014||n===1020?r=e.DEPTH24_STENCIL8:n===1015?r=e.DEPTH32F_STENCIL8:n===1012&&(r=e.DEPTH24_STENCIL8,H(`DepthTexture: 16 bit depth attachment is not supported with stencil. Using 24-bit attachment.`)):n===null||n===1014||n===1020?r=e.DEPTH_COMPONENT24:n===1015?r=e.DEPTH_COMPONENT32F:n===1012&&(r=e.DEPTH_COMPONENT16),r}function w(e,t){return y(e)===!0||e.isFramebufferTexture&&e.minFilter!==1003&&e.minFilter!==1006?Math.log2(Math.max(t.width,t.height))+1:e.mipmaps.length>0?e.mipmaps.length:e.isCompressedTexture&&Array.isArray(e.image)?t.mipmaps.length:1}function T(e){let t=new WeakRef(e);r.get(e).__ref=t,m.add(t),h.register(e,t,t)}function E(e){let t=r.get(e).__ref;t!==void 0&&(m.delete(t),h.unregister(t))}function D(e){k(e.target)}function O(e){A(e.target)}function k(e){e.removeEventListener(`dispose`,D),E(e),function(e){let t=r.get(e);if(t.__webglInit===void 0)return;let n=e.source,i=p.get(n);if(i){let r=i[t.__cacheKey];r.usedTimes--,r.usedTimes===0&&j(e),Object.keys(i).length===0&&p.delete(n)}r.remove(e)}(e),e.isVideoTexture&&u.delete(e),e.isHTMLTexture&&d.delete(e)}function A(t){t.removeEventListener(`dispose`,O),E(t),function(t){let n=r.get(t);n.__depthDisposeCallback&&n.__depthDisposeCallback();let i=t.depthTexture;if(i&&i.renderTarget===t&&k(i),t.isWebGLCubeRenderTarget)for(let t=0;t<6;t++){if(Array.isArray(n.__webglFramebuffer[t]))for(let r=0;r<n.__webglFramebuffer[t].length;r++)e.deleteFramebuffer(n.__webglFramebuffer[t][r]);else e.deleteFramebuffer(n.__webglFramebuffer[t]);n.__webglDepthbuffer&&e.deleteRenderbuffer(n.__webglDepthbuffer[t])}else{if(Array.isArray(n.__webglFramebuffer))for(let t=0;t<n.__webglFramebuffer.length;t++)e.deleteFramebuffer(n.__webglFramebuffer[t]);else e.deleteFramebuffer(n.__webglFramebuffer);if(n.__webglDepthbuffer&&e.deleteRenderbuffer(n.__webglDepthbuffer),n.__webglMultisampledFramebuffer&&e.deleteFramebuffer(n.__webglMultisampledFramebuffer),n.__webglColorRenderbuffer)for(let t=0;t<n.__webglColorRenderbuffer.length;t++)n.__webglColorRenderbuffer[t]&&e.deleteRenderbuffer(n.__webglColorRenderbuffer[t]);n.__webglDepthRenderbuffer&&e.deleteRenderbuffer(n.__webglDepthRenderbuffer)}let a=t.textures;for(let t=0,n=a.length;t<n;t++){let n=r.get(a[t]);n.__webglTexture&&(e.deleteTexture(n.__webglTexture),o.memory.textures--),r.remove(a[t])}r.remove(t)}(t)}function j(t){let n=r.get(t);e.deleteTexture(n.__webglTexture);let i=t.source,a=p.get(i);delete a[n.__cacheKey],o.memory.textures--}let M=0;function N(t,i){let a=r.get(t);if(t.isVideoTexture&&function(e){let t=o.render.frame;u.get(e)!==t&&(u.set(e,t),e.update())}(t),t.isRenderTargetTexture===!1&&t.isExternalTexture!==!0&&t.version>0&&a.__version!==t.version){let e=t.image;if(e===null)H(`WebGLRenderer: Texture marked for update but no image data found.`);else if(e.complete===!1)H(`WebGLRenderer: Texture marked for update but image is incomplete`);else{I(a,t,i);return}}else t.isExternalTexture&&(a.__webglTexture=t.sourceTexture?t.sourceTexture:null);n.bindTexture(e.TEXTURE_2D,a.__webglTexture,e.TEXTURE0+i)}function ee(t,o){let s=r.get(t);t.version>0&&s.__version!==t.version?function(t,o,s){if(o.image.length!==6)return;let c=re(t,o),l=o.source;n.bindTexture(e.TEXTURE_CUBE_MAP,t.__webglTexture,e.TEXTURE0+s);let u=r.get(l);if(l.version!==u.__version||c===!0){n.activeTexture(e.TEXTURE0+s);let t=J.getPrimaries(J.workingColorSpace),r=o.colorSpace===``?null:J.getPrimaries(o.colorSpace),d=o.colorSpace===``||t===r?e.NONE:e.BROWSER_DEFAULT_WEBGL;n.pixelStorei(e.UNPACK_FLIP_Y_WEBGL,o.flipY),n.pixelStorei(e.UNPACK_PREMULTIPLY_ALPHA_WEBGL,o.premultiplyAlpha),n.pixelStorei(e.UNPACK_ALIGNMENT,o.unpackAlignment),n.pixelStorei(e.UNPACK_COLORSPACE_CONVERSION_WEBGL,d);let f=o.isCompressedTexture||o.image[0].isCompressedTexture,p=o.image[0]&&o.image[0].isDataTexture,m=[];for(let e=0;e<6;e++)!f&&!p?m[e]=v(o.image[e],!0,i.maxCubemapSize):m[e]=p?o.image[e].image:o.image[e],m[e]=de(o,m[e]);let h=m[0],g=a.convert(o.format,o.colorSpace),_=a.convert(o.type),x=S(o.internalFormat,g,_,o.normalized,o.colorSpace),T=o.isVideoTexture!==!0,E=u.__version===void 0||c===!0,D=l.dataReady,O=w(o,h),k;if(ne(e.TEXTURE_CUBE_MAP,o),o.isDepthTexture){if(x=C(o.format===ft,o.type),E){if(T)n.texStorage2D(e.TEXTURE_CUBE_MAP,1,x,h.width,h.height);else for(let t=0;t<6;t++)n.texImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,0,x,h.width,h.height,0,g,_,null)}}else if(f){T&&E&&n.texStorage2D(e.TEXTURE_CUBE_MAP,O,x,h.width,h.height);for(let t=0;t<6;t++){k=m[t].mipmaps;for(let r=0;r<k.length;r++){let i=k[r];o.format===1023?T?D&&n.texSubImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,r,0,0,i.width,i.height,g,_,i.data):n.texImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,r,x,i.width,i.height,0,g,_,i.data):g===null?H(`WebGLRenderer: Attempt to load unsupported compressed texture format in .setTextureCube()`):T?D&&n.compressedTexSubImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,r,0,0,i.width,i.height,g,i.data):n.compressedTexImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,r,x,i.width,i.height,0,i.data)}}}else{if(k=o.mipmaps,T&&E){k.length>0&&O++;let t=fe(m[0]);n.texStorage2D(e.TEXTURE_CUBE_MAP,O,x,t.width,t.height)}for(let t=0;t<6;t++)if(p){T?D&&n.texSubImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,0,0,0,m[t].width,m[t].height,g,_,m[t].data):n.texImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,0,x,m[t].width,m[t].height,0,g,_,m[t].data);for(let r=0;r<k.length;r++){let i=k[r].image[t].image;T?D&&n.texSubImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,r+1,0,0,i.width,i.height,g,_,i.data):n.texImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,r+1,x,i.width,i.height,0,g,_,i.data)}}else{T?D&&n.texSubImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,0,0,0,g,_,m[t]):n.texImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,0,x,g,_,m[t]);for(let r=0;r<k.length;r++){let i=k[r];T?D&&n.texSubImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,r+1,0,0,g,_,i.image[t]):n.texImage2D(e.TEXTURE_CUBE_MAP_POSITIVE_X+t,r+1,x,g,_,i.image[t])}}}y(o)&&o.mipmapsAutoUpdate===!0&&b(e.TEXTURE_CUBE_MAP),u.__version=l.version,o.onUpdate&&o.onUpdate(o)}t.__version=o.version}(s,t,o):n.bindTexture(e.TEXTURE_CUBE_MAP,s.__webglTexture,e.TEXTURE0+o)}let P={[_e]:e.REPEAT,[ve]:e.CLAMP_TO_EDGE,[ye]:e.MIRRORED_REPEAT},te={[be]:e.NEAREST,[xe]:e.NEAREST_MIPMAP_NEAREST,[R]:e.NEAREST_MIPMAP_LINEAR,[Se]:e.LINEAR,[Ce]:e.LINEAR_MIPMAP_NEAREST,[we]:e.LINEAR_MIPMAP_LINEAR},F={512:e.NEVER,519:e.ALWAYS,513:e.LESS,515:e.LEQUAL,514:e.EQUAL,518:e.GEQUAL,516:e.GREATER,517:e.NOTEQUAL};function ne(n,a){let o=a.magFilter,s=a.minFilter;if(a.type===1015&&a.format!==1026&&a.format!==1027&&t.has(`OES_texture_float_linear`)===!1&&((o!==1003||s!==1003&&s!==1004)&&Sr(`WebGLRenderer: Unable to use linear filtering with floating point textures. OES_texture_float_linear not supported on this device. Falling back to nearest filtering.`),o=be,s=s!==1003&&s!==1006&&a.mipmaps.length>0?xe:be),e.texParameteri(n,e.TEXTURE_WRAP_S,P[a.wrapS]),e.texParameteri(n,e.TEXTURE_WRAP_T,P[a.wrapT]),(n===e.TEXTURE_3D||n===e.TEXTURE_2D_ARRAY)&&e.texParameteri(n,e.TEXTURE_WRAP_R,P[a.wrapR]),e.texParameteri(n,e.TEXTURE_MAG_FILTER,te[o]),e.texParameteri(n,e.TEXTURE_MIN_FILTER,te[s]),a.compareFunction&&(e.texParameteri(n,e.TEXTURE_COMPARE_MODE,e.COMPARE_REF_TO_TEXTURE),e.texParameteri(n,e.TEXTURE_COMPARE_FUNC,F[a.compareFunction])),t.has(`EXT_texture_filter_anisotropic`)===!0){if(a.magFilter===1003||a.minFilter!==1005&&a.minFilter!==1008||a.type===1015&&t.has(`OES_texture_float_linear`)===!1)return;if(a.anisotropy>1||r.get(a).__currentAnisotropy){let o=t.get(`EXT_texture_filter_anisotropic`);e.texParameterf(n,o.TEXTURE_MAX_ANISOTROPY_EXT,Math.min(a.anisotropy,i.getMaxAnisotropy())),r.get(a).__currentAnisotropy=a.anisotropy}}}function re(t,n){let r=!1;t.__webglInit===void 0&&(t.__webglInit=!0,n.addEventListener(`dispose`,D),T(n));let i=n.source,a=p.get(i);a===void 0&&(a={},p.set(i,a));let s=function(e){let t=[];return t.push(e.wrapS),t.push(e.wrapT),t.push(e.wrapR||0),t.push(e.magFilter),t.push(e.minFilter),t.push(e.anisotropy),t.push(e.internalFormat),t.push(e.format),t.push(e.type),t.push(e.generateMipmaps),t.push(e.mipmapsAutoUpdate),t.push(e.premultiplyAlpha),t.push(e.flipY),t.push(e.unpackAlignment),t.push(e.colorSpace),t.join()}(n);if(s!==t.__cacheKey){a[s]===void 0&&(a[s]={texture:e.createTexture(),usedTimes:0},o.memory.textures++,r=!0),a[s].usedTimes++;let i=a[t.__cacheKey];i!==void 0&&(a[t.__cacheKey].usedTimes--,i.usedTimes===0&&j(n)),t.__cacheKey=s,t.__webglTexture=a[s].texture}return r}function ie(e,t,n){return Math.floor(Math.floor(e/n)/t)}function I(t,o,s){let c=e.TEXTURE_2D;(o.isDataArrayTexture||o.isCompressedArrayTexture)&&(c=e.TEXTURE_2D_ARRAY),o.isData3DTexture&&(c=e.TEXTURE_3D);let l=re(t,o),u=o.source;n.bindTexture(c,t.__webglTexture,e.TEXTURE0+s);let f=r.get(u);if(u.version!==f.__version||l===!0){if(n.activeTexture(e.TEXTURE0+s),!(typeof ImageBitmap<`u`&&o.image instanceof ImageBitmap)){let t=J.getPrimaries(J.workingColorSpace),r=o.colorSpace===``?null:J.getPrimaries(o.colorSpace),i=o.colorSpace===``||t===r?e.NONE:e.BROWSER_DEFAULT_WEBGL;n.pixelStorei(e.UNPACK_FLIP_Y_WEBGL,o.flipY),n.pixelStorei(e.UNPACK_PREMULTIPLY_ALPHA_WEBGL,o.premultiplyAlpha),n.pixelStorei(e.UNPACK_COLORSPACE_CONVERSION_WEBGL,i)}n.pixelStorei(e.UNPACK_ALIGNMENT,o.unpackAlignment);let r=v(o.image,!1,i.maxTextureSize);r=de(o,r);let p=a.convert(o.format,o.colorSpace),m=a.convert(o.type),h=S(o.internalFormat,p,m,o.normalized,o.colorSpace,o.isVideoTexture);ne(c,o);let g,_=o.mipmaps,x=o.isVideoTexture!==!0,T=f.__version===void 0||l===!0,E=u.dataReady,D=w(o,r);if(o.isDepthTexture)h=C(o.format===ft,o.type),T&&(x?n.texStorage2D(e.TEXTURE_2D,1,h,r.width,r.height):n.texImage2D(e.TEXTURE_2D,0,h,r.width,r.height,0,p,m,null));else if(o.isDataTexture){if(_.length>0){x&&T&&n.texStorage2D(e.TEXTURE_2D,D,h,_[0].width,_[0].height);for(let t=0,r=_.length;t<r;t++)g=_[t],x?E&&n.texSubImage2D(e.TEXTURE_2D,t,0,0,g.width,g.height,p,m,g.data):n.texImage2D(e.TEXTURE_2D,t,h,g.width,g.height,0,p,m,g.data);o.generateMipmaps=!1}else x?(T&&n.texStorage2D(e.TEXTURE_2D,D,h,r.width,r.height),E&&function(t,r,i,a){let o=t.updateRanges;if(o.length===0)n.texSubImage2D(e.TEXTURE_2D,0,0,0,r.width,r.height,i,a,r.data);else{o.sort((e,t)=>e.start-t.start);let s=0;for(let e=1;e<o.length;e++){let t=o[s],n=o[e],i=t.start+t.count,a=ie(n.start,r.width,4),c=ie(t.start,r.width,4);n.start<=i+1&&a===c&&ie(n.start+n.count-1,r.width,4)===a?t.count=Math.max(t.count,n.start+n.count-t.start):(++s,o[s]=n)}o.length=s+1;let c=n.getParameter(e.UNPACK_ROW_LENGTH),l=n.getParameter(e.UNPACK_SKIP_PIXELS),u=n.getParameter(e.UNPACK_SKIP_ROWS);n.pixelStorei(e.UNPACK_ROW_LENGTH,r.width);for(let t=0,s=o.length;t<s;t++){let s=o[t],c=Math.floor(s.start/4),l=Math.ceil(s.count/4),u=c%r.width,d=Math.floor(c/r.width);n.pixelStorei(e.UNPACK_SKIP_PIXELS,u),n.pixelStorei(e.UNPACK_SKIP_ROWS,d),n.texSubImage2D(e.TEXTURE_2D,0,u,d,l,1,i,a,r.data)}t.clearUpdateRanges(),n.pixelStorei(e.UNPACK_ROW_LENGTH,c),n.pixelStorei(e.UNPACK_SKIP_PIXELS,l),n.pixelStorei(e.UNPACK_SKIP_ROWS,u)}}(o,r,p,m)):n.texImage2D(e.TEXTURE_2D,0,h,r.width,r.height,0,p,m,r.data)}else if(o.isCompressedTexture){if(o.isCompressedArrayTexture){x&&T&&n.texStorage3D(e.TEXTURE_2D_ARRAY,D,h,_[0].width,_[0].height,r.depth);for(let t=0,i=_.length;t<i;t++)if(g=_[t],o.format!==1023){if(p!==null){if(x){if(E){if(o.layerUpdates.size>0){let r=tf(g.width,g.height,o.format,o.type);for(let i of o.layerUpdates){let a=g.data.subarray(i*r/g.data.BYTES_PER_ELEMENT,(i+1)*r/g.data.BYTES_PER_ELEMENT);n.compressedTexSubImage3D(e.TEXTURE_2D_ARRAY,t,0,0,i,g.width,g.height,1,p,a)}}else n.compressedTexSubImage3D(e.TEXTURE_2D_ARRAY,t,0,0,0,g.width,g.height,r.depth,p,g.data)}}else n.compressedTexImage3D(e.TEXTURE_2D_ARRAY,t,h,g.width,g.height,r.depth,0,g.data,0,0)}else H(`WebGLRenderer: Attempt to load unsupported compressed texture format in .uploadTexture()`)}else x?E&&n.texSubImage3D(e.TEXTURE_2D_ARRAY,t,0,0,0,g.width,g.height,r.depth,p,m,g.data):n.texImage3D(e.TEXTURE_2D_ARRAY,t,h,g.width,g.height,r.depth,0,p,m,g.data);o.layerUpdates.size>0&&o.clearLayerUpdates()}else{x&&T&&n.texStorage2D(e.TEXTURE_2D,D,h,_[0].width,_[0].height);for(let t=0,r=_.length;t<r;t++)g=_[t],o.format===1023?x?E&&n.texSubImage2D(e.TEXTURE_2D,t,0,0,g.width,g.height,p,m,g.data):n.texImage2D(e.TEXTURE_2D,t,h,g.width,g.height,0,p,m,g.data):p===null?H(`WebGLRenderer: Attempt to load unsupported compressed texture format in .uploadTexture()`):x?E&&n.compressedTexSubImage2D(e.TEXTURE_2D,t,0,0,g.width,g.height,p,g.data):n.compressedTexImage2D(e.TEXTURE_2D,t,h,g.width,g.height,0,g.data)}}else if(o.isDataArrayTexture){if(x){if(T&&n.texStorage3D(e.TEXTURE_2D_ARRAY,D,h,r.width,r.height,r.depth),E){if(o.layerUpdates.size>0){let t=tf(r.width,r.height,o.format,o.type);for(let i of o.layerUpdates){let a=r.data.subarray(i*t/r.data.BYTES_PER_ELEMENT,(i+1)*t/r.data.BYTES_PER_ELEMENT);n.texSubImage3D(e.TEXTURE_2D_ARRAY,0,0,0,i,r.width,r.height,1,p,m,a)}o.clearLayerUpdates()}else n.texSubImage3D(e.TEXTURE_2D_ARRAY,0,0,0,0,r.width,r.height,r.depth,p,m,r.data)}}else n.texImage3D(e.TEXTURE_2D_ARRAY,0,h,r.width,r.height,r.depth,0,p,m,r.data)}else if(o.isData3DTexture)x?(T&&n.texStorage3D(e.TEXTURE_3D,D,h,r.width,r.height,r.depth),E&&n.texSubImage3D(e.TEXTURE_3D,0,0,0,0,r.width,r.height,r.depth,p,m,r.data)):n.texImage3D(e.TEXTURE_3D,0,h,r.width,r.height,r.depth,0,p,m,r.data);else if(o.isFramebufferTexture){if(T){if(x)n.texStorage2D(e.TEXTURE_2D,D,h,r.width,r.height);else{let t=r.width,i=r.height;for(let r=0;r<D;r++)n.texImage2D(e.TEXTURE_2D,r,h,t,i,0,p,m,null),t>>=1,i>>=1}}}else if(o.isHTMLTexture){if(typeof e.texElementSubImage2D==`function`){let i=e.canvas,a;if(i.getAttribute(`content`)!==`drawable`&&i.setAttribute(`content`,`drawable`),r.hasAttribute(`drawable`)||r.setAttribute(`drawable`,``),r.parentNode!==i){i.appendChild(r),d.add(o),i.onpaint=e=>{let t=e.changedElements;for(let e of d)t.includes(e.image)&&(e.needsUpdate=!0)},i.requestPaint();return}try{a=i.getElementImageDefaultSize(r)}catch(e){if(e.name!==`InvalidStateError`)throw e;i.requestPaint();return}let s=Math.ceil(a.width),c=Math.ceil(a.height);if(s===0||c===0)return;(T||t.__width!==s||t.__height!==c)&&(n.texImage2D(e.TEXTURE_2D,0,e.RGBA8,s,c,0,e.RGBA,e.UNSIGNED_BYTE,null),t.__width=s,t.__height=c),e.texElementSubImage2D(e.TEXTURE_2D,0,0,0,r,{width:s,height:c}),e.texParameteri(e.TEXTURE_2D,e.TEXTURE_MIN_FILTER,e.LINEAR),e.texParameteri(e.TEXTURE_2D,e.TEXTURE_WRAP_S,e.CLAMP_TO_EDGE),e.texParameteri(e.TEXTURE_2D,e.TEXTURE_WRAP_T,e.CLAMP_TO_EDGE)}}else if(_.length>0){if(x&&T){let t=fe(_[0]);n.texStorage2D(e.TEXTURE_2D,D,h,t.width,t.height)}for(let t=0,r=_.length;t<r;t++)g=_[t],x?E&&n.texSubImage2D(e.TEXTURE_2D,t,0,0,p,m,g):n.texImage2D(e.TEXTURE_2D,t,h,p,m,g);o.generateMipmaps=!1}else if(x){if(T){let t=fe(r);n.texStorage2D(e.TEXTURE_2D,D,h,t.width,t.height)}E&&n.texSubImage2D(e.TEXTURE_2D,0,0,0,p,m,r)}else n.texImage2D(e.TEXTURE_2D,0,h,p,m,r);y(o)&&o.mipmapsAutoUpdate===!0&&b(c),f.__version=u.version,o.onUpdate&&o.onUpdate(o)}t.__version=o.version}function L(t,i,o,c,l,u){let d=a.convert(o.format,o.colorSpace),f=a.convert(o.type),p=S(o.internalFormat,d,f,o.normalized,o.colorSpace),m=r.get(i),h=r.get(o);if(h.__renderTarget=i,!m.__hasExternalTextures){let t=Math.max(1,i.width>>u),r=Math.max(1,i.height>>u);l===e.TEXTURE_3D||l===e.TEXTURE_2D_ARRAY?n.texImage3D(l,u,p,t,r,i.depth,0,d,f,null):n.texImage2D(l,u,p,t,r,0,d,f,null)}n.bindFramebuffer(e.FRAMEBUFFER,t),ue(i)?s.framebufferTexture2DMultisampleEXT(e.FRAMEBUFFER,c,l,h.__webglTexture,0,le(i)):(l===e.TEXTURE_2D||l>=e.TEXTURE_CUBE_MAP_POSITIVE_X&&l<=e.TEXTURE_CUBE_MAP_NEGATIVE_Z)&&e.framebufferTexture2D(e.FRAMEBUFFER,c,l,h.__webglTexture,u),n.bindFramebuffer(e.FRAMEBUFFER,null)}function ae(t,n,r){if(e.bindRenderbuffer(e.RENDERBUFFER,t),n.depthBuffer){let i=n.depthTexture,a=i&&i.isDepthTexture?i.type:null,o=C(n.stencilBuffer,a),c=n.stencilBuffer?e.DEPTH_STENCIL_ATTACHMENT:e.DEPTH_ATTACHMENT;ue(n)?s.renderbufferStorageMultisampleEXT(e.RENDERBUFFER,le(n),o,n.width,n.height):r?e.renderbufferStorageMultisample(e.RENDERBUFFER,le(n),o,n.width,n.height):e.renderbufferStorage(e.RENDERBUFFER,o,n.width,n.height),e.framebufferRenderbuffer(e.FRAMEBUFFER,c,e.RENDERBUFFER,t)}else{let t=n.textures;for(let i=0;i<t.length;i++){let o=t[i],c=a.convert(o.format,o.colorSpace),l=a.convert(o.type),u=S(o.internalFormat,c,l,o.normalized,o.colorSpace);ue(n)?s.renderbufferStorageMultisampleEXT(e.RENDERBUFFER,le(n),u,n.width,n.height):r?e.renderbufferStorageMultisample(e.RENDERBUFFER,le(n),u,n.width,n.height):e.renderbufferStorage(e.RENDERBUFFER,u,n.width,n.height)}}e.bindRenderbuffer(e.RENDERBUFFER,null)}function oe(t,i,a){let o=i.isWebGLCubeRenderTarget===!0;if(n.bindFramebuffer(e.FRAMEBUFFER,t),!(i.depthTexture&&i.depthTexture.isDepthTexture))throw Error(`THREE.WebGLTextures: renderTarget.depthTexture must be an instance of THREE.DepthTexture.`);let c=r.get(i.depthTexture);c.__renderTarget=i;let l=o?i.depthTexture.image[0]:i.depthTexture.image;c.__webglTexture&&l.width===i.width&&l.height===i.height||(l.width=i.width,l.height=i.height,i.depthTexture.needsUpdate=!0),o?ee(i.depthTexture,0):N(i.depthTexture,0);let u=c.__webglTexture,d=le(i),f=o?e.TEXTURE_CUBE_MAP_POSITIVE_X+a:e.TEXTURE_2D,p=i.depthTexture.format===1027?e.DEPTH_STENCIL_ATTACHMENT:e.DEPTH_ATTACHMENT;if(i.depthTexture.format===1026)ue(i)?s.framebufferTexture2DMultisampleEXT(e.FRAMEBUFFER,p,f,u,0,d):e.framebufferTexture2D(e.FRAMEBUFFER,p,f,u,0);else if(i.depthTexture.format===1027)ue(i)?s.framebufferTexture2DMultisampleEXT(e.FRAMEBUFFER,p,f,u,0,d):e.framebufferTexture2D(e.FRAMEBUFFER,p,f,u,0);else throw Error(`THREE.WebGLTextures: Unknown depthTexture format.`)}function se(t){let i=r.get(t),a=t.isWebGLCubeRenderTarget===!0;if(i.__boundDepthTexture!==t.depthTexture){let e=t.depthTexture;if(i.__depthDisposeCallback&&i.__depthDisposeCallback(),e){let t=()=>{delete i.__boundDepthTexture,delete i.__depthDisposeCallback,e.removeEventListener(`dispose`,t)};e.addEventListener(`dispose`,t),i.__depthDisposeCallback=t}i.__boundDepthTexture=e}if(t.depthTexture&&!i.__autoAllocateDepthBuffer){if(a)for(let e=0;e<6;e++)oe(i.__webglFramebuffer[e],t,e);else t.texture.mipmaps.length>0?oe(i.__webglFramebuffer[0],t,0):oe(i.__webglFramebuffer,t,0)}else if(a){i.__webglDepthbuffer=[];for(let r=0;r<6;r++)if(n.bindFramebuffer(e.FRAMEBUFFER,i.__webglFramebuffer[r]),i.__webglDepthbuffer[r]===void 0)i.__webglDepthbuffer[r]=e.createRenderbuffer(),ae(i.__webglDepthbuffer[r],t,!1);else{let n=t.stencilBuffer?e.DEPTH_STENCIL_ATTACHMENT:e.DEPTH_ATTACHMENT,a=i.__webglDepthbuffer[r];e.bindRenderbuffer(e.RENDERBUFFER,a),e.framebufferRenderbuffer(e.FRAMEBUFFER,n,e.RENDERBUFFER,a)}}else if(t.texture.mipmaps.length>0?n.bindFramebuffer(e.FRAMEBUFFER,i.__webglFramebuffer[0]):n.bindFramebuffer(e.FRAMEBUFFER,i.__webglFramebuffer),i.__webglDepthbuffer===void 0)i.__webglDepthbuffer=e.createRenderbuffer(),ae(i.__webglDepthbuffer,t,!1);else{let n=t.stencilBuffer?e.DEPTH_STENCIL_ATTACHMENT:e.DEPTH_ATTACHMENT,r=i.__webglDepthbuffer;e.bindRenderbuffer(e.RENDERBUFFER,r),e.framebufferRenderbuffer(e.FRAMEBUFFER,n,e.RENDERBUFFER,r)}n.bindFramebuffer(e.FRAMEBUFFER,null)}let ce=[];function le(e){return Math.min(i.maxSamples,e.samples)}function ue(e){let n=r.get(e);return e.samples>0&&t.has(`WEBGL_multisampled_render_to_texture`)===!0&&n.__useRenderToTexture!==!1}function de(e,t){let n=e.colorSpace,r=e.format,i=e.type;return e.isCompressedTexture===!0||e.isVideoTexture===!0||n!==`srgb-linear`&&n!==``&&(J.getTransfer(n)===`srgb`?(r!==1023||i!==1009)&&H(`WebGLTextures: sRGB encoded textures have to use RGBAFormat and UnsignedByteType.`):U(`WebGLTextures: Unsupported texture color space:`,n)),t}function fe(e){return typeof HTMLImageElement<`u`&&e instanceof HTMLImageElement?(l.width=e.naturalWidth||e.width,l.height=e.naturalHeight||e.height):typeof VideoFrame<`u`&&e instanceof VideoFrame?(l.width=e.displayWidth,l.height=e.displayHeight):(l.width=e.width,l.height=e.height),l}this.allocateTextureUnit=function(){let e=M;return e>=i.maxTextures&&H(`WebGLTextures: Trying to use `+(e+1)+` texture units while this GPU supports only `+i.maxTextures),M+=1,e},this.resetTextureUnits=function(){M=0},this.getTextureUnits=function(){return M},this.setTextureUnits=function(e){M=e},this.setTexture2D=N,this.setTexture2DArray=function(t,i){let a=r.get(t);t.isRenderTargetTexture===!1&&t.version>0&&a.__version!==t.version?I(a,t,i):(t.isExternalTexture&&(a.__webglTexture=t.sourceTexture?t.sourceTexture:null),n.bindTexture(e.TEXTURE_2D_ARRAY,a.__webglTexture,e.TEXTURE0+i))},this.setTexture3D=function(t,i){let a=r.get(t);t.isRenderTargetTexture===!1&&t.version>0&&a.__version!==t.version?I(a,t,i):n.bindTexture(e.TEXTURE_3D,a.__webglTexture,e.TEXTURE0+i)},this.setTextureCube=ee,this.rebindTextures=function(t,n,i){let a=r.get(t);n!==void 0&&L(a.__webglFramebuffer,t,t.texture,e.COLOR_ATTACHMENT0,e.TEXTURE_2D,0),i!==void 0&&se(t)},this.setupRenderTarget=function(t){let i=t.texture,s=r.get(t),c=r.get(i);t.addEventListener(`dispose`,O),T(t);let l=t.textures,u=t.isWebGLCubeRenderTarget===!0,d=l.length>1;if(d||(c.__webglTexture===void 0&&(c.__webglTexture=e.createTexture()),c.__version=i.version,o.memory.textures++),u){s.__webglFramebuffer=[];for(let t=0;t<6;t++)if(i.mipmaps.length>0){s.__webglFramebuffer[t]=[];for(let n=0;n<i.mipmaps.length;n++)s.__webglFramebuffer[t][n]=e.createFramebuffer()}else s.__webglFramebuffer[t]=e.createFramebuffer()}else{if(i.mipmaps.length>0){s.__webglFramebuffer=[];for(let t=0;t<i.mipmaps.length;t++)s.__webglFramebuffer[t]=e.createFramebuffer()}else s.__webglFramebuffer=e.createFramebuffer();if(d)for(let t=0,n=l.length;t<n;t++){let n=r.get(l[t]);n.__webglTexture===void 0&&(n.__webglTexture=e.createTexture(),o.memory.textures++)}if(t.samples>0&&ue(t)===!1){s.__webglMultisampledFramebuffer=e.createFramebuffer(),s.__webglColorRenderbuffer=[],n.bindFramebuffer(e.FRAMEBUFFER,s.__webglMultisampledFramebuffer);for(let n=0;n<l.length;n++){let r=l[n];s.__webglColorRenderbuffer[n]=e.createRenderbuffer(),e.bindRenderbuffer(e.RENDERBUFFER,s.__webglColorRenderbuffer[n]);let i=a.convert(r.format,r.colorSpace),o=a.convert(r.type),c=S(r.internalFormat,i,o,r.normalized,r.colorSpace,t.isXRRenderTarget===!0),u=le(t);e.renderbufferStorageMultisample(e.RENDERBUFFER,u,c,t.width,t.height),e.framebufferRenderbuffer(e.FRAMEBUFFER,e.COLOR_ATTACHMENT0+n,e.RENDERBUFFER,s.__webglColorRenderbuffer[n])}e.bindRenderbuffer(e.RENDERBUFFER,null),t.depthBuffer&&(s.__webglDepthRenderbuffer=e.createRenderbuffer(),ae(s.__webglDepthRenderbuffer,t,!0)),n.bindFramebuffer(e.FRAMEBUFFER,null)}}if(u){n.bindTexture(e.TEXTURE_CUBE_MAP,c.__webglTexture),ne(e.TEXTURE_CUBE_MAP,i);for(let n=0;n<6;n++)if(i.mipmaps.length>0)for(let r=0;r<i.mipmaps.length;r++)L(s.__webglFramebuffer[n][r],t,i,e.COLOR_ATTACHMENT0,e.TEXTURE_CUBE_MAP_POSITIVE_X+n,r);else L(s.__webglFramebuffer[n],t,i,e.COLOR_ATTACHMENT0,e.TEXTURE_CUBE_MAP_POSITIVE_X+n,0);y(i)?b(e.TEXTURE_CUBE_MAP):i.mipmaps.length>0&&e.texParameteri(e.TEXTURE_CUBE_MAP,e.TEXTURE_MAX_LEVEL,i.mipmaps.length-1),n.unbindTexture()}else if(d){for(let i=0,a=l.length;i<a;i++){let a=l[i],o=r.get(a),c=e.TEXTURE_2D;(t.isWebGL3DRenderTarget||t.isWebGLArrayRenderTarget)&&(c=t.isWebGL3DRenderTarget?e.TEXTURE_3D:e.TEXTURE_2D_ARRAY),n.bindTexture(c,o.__webglTexture),ne(c,a),L(s.__webglFramebuffer,t,a,e.COLOR_ATTACHMENT0+i,c,0),y(a)&&b(c)}n.unbindTexture()}else{let r=e.TEXTURE_2D;if((t.isWebGL3DRenderTarget||t.isWebGLArrayRenderTarget)&&(r=t.isWebGL3DRenderTarget?e.TEXTURE_3D:e.TEXTURE_2D_ARRAY),n.bindTexture(r,c.__webglTexture),ne(r,i),i.mipmaps.length>0)for(let n=0;n<i.mipmaps.length;n++)L(s.__webglFramebuffer[n],t,i,e.COLOR_ATTACHMENT0,r,n);else L(s.__webglFramebuffer,t,i,e.COLOR_ATTACHMENT0,r,0);y(i)?b(r):i.mipmaps.length>0&&e.texParameteri(r,e.TEXTURE_MAX_LEVEL,i.mipmaps.length-1),n.unbindTexture()}t.depthBuffer&&se(t)},this.updateRenderTargetMipmap=function(e){let t=e.textures;for(let i=0,a=t.length;i<a;i++){let a=t[i];if(y(a)&&a.mipmapsAutoUpdate===!0){let t=x(e),i=r.get(a).__webglTexture;n.bindTexture(t,i),b(t),n.unbindTexture()}}},this.updateMultisampleRenderTarget=function(t){if(t.samples>0){if(ue(t)===!1){let i=t.textures,a=t.width,o=t.height,s=e.COLOR_BUFFER_BIT,l=t.stencilBuffer?e.DEPTH_STENCIL_ATTACHMENT:e.DEPTH_ATTACHMENT,u=r.get(t),d=i.length>1;if(d)for(let t=0;t<i.length;t++)n.bindFramebuffer(e.FRAMEBUFFER,u.__webglMultisampledFramebuffer),e.framebufferRenderbuffer(e.FRAMEBUFFER,e.COLOR_ATTACHMENT0+t,e.RENDERBUFFER,null),n.bindFramebuffer(e.FRAMEBUFFER,u.__webglFramebuffer),e.framebufferTexture2D(e.DRAW_FRAMEBUFFER,e.COLOR_ATTACHMENT0+t,e.TEXTURE_2D,null,0);n.bindFramebuffer(e.READ_FRAMEBUFFER,u.__webglMultisampledFramebuffer),t.texture.mipmaps.length>0?n.bindFramebuffer(e.DRAW_FRAMEBUFFER,u.__webglFramebuffer[0]):n.bindFramebuffer(e.DRAW_FRAMEBUFFER,u.__webglFramebuffer);for(let n=0;n<i.length;n++){if(t.resolveDepthBuffer&&(t.depthBuffer&&(s|=e.DEPTH_BUFFER_BIT),t.stencilBuffer&&t.resolveStencilBuffer&&(s|=e.STENCIL_BUFFER_BIT)),d){e.framebufferRenderbuffer(e.READ_FRAMEBUFFER,e.COLOR_ATTACHMENT0,e.RENDERBUFFER,u.__webglColorRenderbuffer[n]);let t=r.get(i[n]).__webglTexture;e.framebufferTexture2D(e.DRAW_FRAMEBUFFER,e.COLOR_ATTACHMENT0,e.TEXTURE_2D,t,0)}e.blitFramebuffer(0,0,a,o,0,0,a,o,s,e.NEAREST),c===!0&&(ce.length=0,ce.push(e.COLOR_ATTACHMENT0+n),t.depthBuffer&&t.storeMultisampledDepthBuffer===!1&&ce.push(l),e.invalidateFramebuffer(e.READ_FRAMEBUFFER,ce))}if(n.bindFramebuffer(e.READ_FRAMEBUFFER,null),n.bindFramebuffer(e.DRAW_FRAMEBUFFER,null),d)for(let t=0;t<i.length;t++){n.bindFramebuffer(e.FRAMEBUFFER,u.__webglMultisampledFramebuffer),e.framebufferRenderbuffer(e.FRAMEBUFFER,e.COLOR_ATTACHMENT0+t,e.RENDERBUFFER,u.__webglColorRenderbuffer[t]);let a=r.get(i[t]).__webglTexture;n.bindFramebuffer(e.FRAMEBUFFER,u.__webglFramebuffer),e.framebufferTexture2D(e.DRAW_FRAMEBUFFER,e.COLOR_ATTACHMENT0+t,e.TEXTURE_2D,a,0)}n.bindFramebuffer(e.DRAW_FRAMEBUFFER,u.__webglMultisampledFramebuffer)}else if(t.depthBuffer&&t.storeMultisampledDepthBuffer===!1&&c){let n=t.stencilBuffer?e.DEPTH_STENCIL_ATTACHMENT:e.DEPTH_ATTACHMENT;e.invalidateFramebuffer(e.DRAW_FRAMEBUFFER,[n])}}},this.setupDepthRenderbuffer=se,this.setupFrameBufferTexture=L,this.useMultisampledRTT=ue,this.dispose=function(){for(let e of m){let t=e.deref();t!==void 0&&(t.isRenderTarget===!0?A(t):k(t))}m.clear(),d.clear()}}function m_(e,t){return{convert:function(n,r=``){let i,a=J.getTransfer(r);if(n===1009)return e.UNSIGNED_BYTE;if(n===1017)return e.UNSIGNED_SHORT_4_4_4_4;if(n===1018)return e.UNSIGNED_SHORT_5_5_5_1;if(n===35902)return e.UNSIGNED_INT_5_9_9_9_REV;if(n===35899)return e.UNSIGNED_INT_10F_11F_11F_REV;if(n===1010)return e.BYTE;if(n===1011)return e.SHORT;if(n===1012)return e.UNSIGNED_SHORT;if(n===1013)return e.INT;if(n===1014)return e.UNSIGNED_INT;if(n===1015)return e.FLOAT;if(n===1016)return e.HALF_FLOAT;if(n===1021)return e.ALPHA;if(n===1022)return e.RGB;if(n===1023)return e.RGBA;if(n===1026)return e.DEPTH_COMPONENT;if(n===1027)return e.DEPTH_STENCIL;if(n===1028)return e.RED;if(n===1029)return e.RED_INTEGER;if(n===1030)return e.RG;if(n===1031)return e.RG_INTEGER;if(n===1033)return e.RGBA_INTEGER;if(n===33776||n===33777||n===33778||n===33779){if(a===`srgb`){if((i=t.get(`WEBGL_compressed_texture_s3tc_srgb`))!==null){if(n===33776)return i.COMPRESSED_SRGB_S3TC_DXT1_EXT;if(n===33777)return i.COMPRESSED_SRGB_ALPHA_S3TC_DXT1_EXT;if(n===33778)return i.COMPRESSED_SRGB_ALPHA_S3TC_DXT3_EXT;if(n===33779)return i.COMPRESSED_SRGB_ALPHA_S3TC_DXT5_EXT}else return null}else if((i=t.get(`WEBGL_compressed_texture_s3tc`))!==null){if(n===33776)return i.COMPRESSED_RGB_S3TC_DXT1_EXT;if(n===33777)return i.COMPRESSED_RGBA_S3TC_DXT1_EXT;if(n===33778)return i.COMPRESSED_RGBA_S3TC_DXT3_EXT;if(n===33779)return i.COMPRESSED_RGBA_S3TC_DXT5_EXT}else return null}if(n===35840||n===35841||n===35842||n===35843){if((i=t.get(`WEBGL_compressed_texture_pvrtc`))!==null){if(n===35840)return i.COMPRESSED_RGB_PVRTC_4BPPV1_IMG;if(n===35841)return i.COMPRESSED_RGB_PVRTC_2BPPV1_IMG;if(n===35842)return i.COMPRESSED_RGBA_PVRTC_4BPPV1_IMG;if(n===35843)return i.COMPRESSED_RGBA_PVRTC_2BPPV1_IMG}else return null}if(n===36196||n===37492||n===37496||n===37488||n===37489||n===37490||n===37491){if((i=t.get(`WEBGL_compressed_texture_etc`))!==null){if(n===36196||n===37492)return a===`srgb`?i.COMPRESSED_SRGB8_ETC2:i.COMPRESSED_RGB8_ETC2;if(n===37496)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ETC2_EAC:i.COMPRESSED_RGBA8_ETC2_EAC;if(n===37488)return i.COMPRESSED_R11_EAC;if(n===37489)return i.COMPRESSED_SIGNED_R11_EAC;if(n===37490)return i.COMPRESSED_RG11_EAC;if(n===37491)return i.COMPRESSED_SIGNED_RG11_EAC}else return null}if(n===37808||n===37809||n===37810||n===37811||n===37812||n===37813||n===37814||n===37815||n===37816||n===37817||n===37818||n===37819||n===37820||n===37821){if((i=t.get(`WEBGL_compressed_texture_astc`))!==null){if(n===37808)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_4x4_KHR:i.COMPRESSED_RGBA_ASTC_4x4_KHR;if(n===37809)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_5x4_KHR:i.COMPRESSED_RGBA_ASTC_5x4_KHR;if(n===37810)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_5x5_KHR:i.COMPRESSED_RGBA_ASTC_5x5_KHR;if(n===37811)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_6x5_KHR:i.COMPRESSED_RGBA_ASTC_6x5_KHR;if(n===37812)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_6x6_KHR:i.COMPRESSED_RGBA_ASTC_6x6_KHR;if(n===37813)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_8x5_KHR:i.COMPRESSED_RGBA_ASTC_8x5_KHR;if(n===37814)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_8x6_KHR:i.COMPRESSED_RGBA_ASTC_8x6_KHR;if(n===37815)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_8x8_KHR:i.COMPRESSED_RGBA_ASTC_8x8_KHR;if(n===37816)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_10x5_KHR:i.COMPRESSED_RGBA_ASTC_10x5_KHR;if(n===37817)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_10x6_KHR:i.COMPRESSED_RGBA_ASTC_10x6_KHR;if(n===37818)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_10x8_KHR:i.COMPRESSED_RGBA_ASTC_10x8_KHR;if(n===37819)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_10x10_KHR:i.COMPRESSED_RGBA_ASTC_10x10_KHR;if(n===37820)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_12x10_KHR:i.COMPRESSED_RGBA_ASTC_12x10_KHR;if(n===37821)return a===`srgb`?i.COMPRESSED_SRGB8_ALPHA8_ASTC_12x12_KHR:i.COMPRESSED_RGBA_ASTC_12x12_KHR}else return null}if(n===36492||n===36494||n===36495){if((i=t.get(`EXT_texture_compression_bptc`))!==null){if(n===36492)return a===`srgb`?i.COMPRESSED_SRGB_ALPHA_BPTC_UNORM_EXT:i.COMPRESSED_RGBA_BPTC_UNORM_EXT;if(n===36494)return i.COMPRESSED_RGB_BPTC_SIGNED_FLOAT_EXT;if(n===36495)return i.COMPRESSED_RGB_BPTC_UNSIGNED_FLOAT_EXT}else return null}if(n===36283||n===36284||n===36285||n===36286){if((i=t.get(`EXT_texture_compression_rgtc`))!==null){if(n===36283)return i.COMPRESSED_RED_RGTC1_EXT;if(n===36284)return i.COMPRESSED_SIGNED_RED_RGTC1_EXT;if(n===36285)return i.COMPRESSED_RED_GREEN_RGTC2_EXT;if(n===36286)return i.COMPRESSED_SIGNED_RED_GREEN_RGTC2_EXT}else return null}return n===1020?e.UNSIGNED_INT_24_8:e[n]===void 0?null:e[n]}}}var h_=`
void main() {

	gl_Position = vec4( position, 1.0 );

}`,g_=`
uniform sampler2DArray depthColor;
uniform float depthWidth;
uniform float depthHeight;

void main() {

	vec2 coord = vec2( gl_FragCoord.x / depthWidth, gl_FragCoord.y / depthHeight );

	if ( coord.x >= 1.0 ) {

		gl_FragDepth = texture( depthColor, vec3( coord.x - 1.0, coord.y, 1 ) ).r;

	} else {

		gl_FragDepth = texture( depthColor, vec3( coord.x, coord.y, 0 ) ).r;

	}

}`,__=class{constructor(){this.texture=null,this.mesh=null,this.depthNear=0,this.depthFar=0}init(e,t){if(this.texture===null){let n=new wl(e.texture);(e.depthNear!==t.depthNear||e.depthFar!==t.depthFar)&&(this.depthNear=e.depthNear,this.depthFar=e.depthFar),this.texture=n}}getMesh(e){if(this.texture!==null&&this.mesh===null){let t=e.cameras[0].viewport,n=new su({vertexShader:h_,fragmentShader:g_,uniforms:{depthColor:{value:this.texture},depthWidth:{value:t.z},depthHeight:{value:t.w}}});this.mesh=new dl(new El(20,20),n)}return this.mesh}reset(){this.texture=null,this.mesh=null}getDepthTexture(){return this.texture}},v_=class extends wr{constructor(e,t){super();let n=this,r=null,i=1,a=null,o=`local-floor`,s=1,c=null,l=null,u=null,d=null,f=null,p=null,m=typeof XRWebGLBinding<`u`,h=new __,g={},_=t.getContextAttributes(),v=null,y=null,b=[],x=[],S=new G,C=null,w=null,T=new dd;T.viewport=new xi;let E=new dd;E.viewport=new xi;let D=[T,E],O=new _d,k=null,A=null;function j(e){let t=x.indexOf(e.inputSource);if(t===-1)return;let n=b[t];n!==void 0&&(n.update(e.inputSource,e.frame,c||a),n.dispatchEvent({type:e.type,data:e.inputSource}))}function M(){r.removeEventListener(`select`,j),r.removeEventListener(`selectstart`,j),r.removeEventListener(`selectend`,j),r.removeEventListener(`squeeze`,j),r.removeEventListener(`squeezestart`,j),r.removeEventListener(`squeezeend`,j),r.removeEventListener(`end`,M),r.removeEventListener(`inputsourceschange`,N);for(let e=0;e<b.length;e++){let t=x[e];t!==null&&(x[e]=null,b[e].disconnect(t))}k=null,A=null,h.reset();for(let e in g)delete g[e];if(e.setRenderTarget(v),f=null,d=null,u=null,r=null,y=null,te.stop(),n.isPresenting=!1,e.setPixelRatio(C),e.setSize(S.width,S.height,!1),w!==null){let e=w.camera;e.fov=w.fov,e.zoom=w.zoom,e.updateProjectionMatrix(),w=null}n.dispatchEvent({type:`sessionend`})}function N(e){for(let t=0;t<e.removed.length;t++){let n=e.removed[t],r=x.indexOf(n);r>=0&&(x[r]=null,b[r].disconnect(n))}for(let t=0;t<e.added.length;t++){let n=e.added[t],r=x.indexOf(n);if(r===-1){for(let e=0;e<b.length;e++)if(e>=x.length){x.push(n),r=e;break}else if(x[e]===null){x[e]=n,r=e;break}if(r===-1)break}let i=b[r];i&&i.connect(n)}}function ee(e,t){t===null?e.matrixWorld.copy(e.matrix):e.matrixWorld.multiplyMatrices(t.matrixWorld,e.matrix),e.matrixWorldInverse.copy(e.matrixWorld).invert()}this.cameraAutoUpdate=!0,this.enabled=!1,this.isPresenting=!1,this.getController=function(e){let t=b[e];return t===void 0&&(t=new io,b[e]=t),t.getTargetRaySpace()},this.getControllerGrip=function(e){let t=b[e];return t===void 0&&(t=new io,b[e]=t),t.getGripSpace()},this.getHand=function(e){let t=b[e];return t===void 0&&(t=new io,b[e]=t),t.getHandSpace()},this.setFramebufferScaleFactor=function(e){i=e,n.isPresenting===!0&&H(`WebXRManager: Cannot change framebuffer scale while presenting.`)},this.setReferenceSpaceType=function(e){o=e,n.isPresenting===!0&&H(`WebXRManager: Cannot change reference space type while presenting.`)},this.getReferenceSpace=function(){return c||a},this.setReferenceSpace=function(e){c=e},this.getBaseLayer=function(){return d===null?f:d},this.getBinding=function(){return u===null&&m&&(u=new XRWebGLBinding(r,t)),u},this.getFrame=function(){return p},this.getSession=function(){return r},this.setSession=async function(l){if((r=l)!==null){if(v=e.getRenderTarget(),r.addEventListener(`select`,j),r.addEventListener(`selectstart`,j),r.addEventListener(`selectend`,j),r.addEventListener(`squeeze`,j),r.addEventListener(`squeezestart`,j),r.addEventListener(`squeezeend`,j),r.addEventListener(`end`,M),r.addEventListener(`inputsourceschange`,N),_.xrCompatible!==!0&&await t.makeXRCompatible(),C=e.getPixelRatio(),e.getSize(S),m&&`createProjectionLayer`in XRWebGLBinding.prototype){let n=null,a=null,o=null;_.depth&&(o=_.stencil?t.DEPTH24_STENCIL8:t.DEPTH_COMPONENT24,n=_.stencil?ft:dt,a=_.stencil?st:nt);let s={colorFormat:t.RGBA8,depthFormat:o,scaleFactor:i};u=this.getBinding(),d=u.createProjectionLayer(s),r.updateRenderState({layers:[d]}),e.setPixelRatio(1),e.setSize(d.textureWidth,d.textureHeight,!1),y=new Ci(d.textureWidth,d.textureHeight,{format:ut,type:Te,depthTexture:new Sl(d.textureWidth,d.textureHeight,a,void 0,void 0,void 0,void 0,void 0,void 0,n),stencilBuffer:_.stencil,colorSpace:e.outputColorSpace,samples:_.antialias?4:0,resolveDepthBuffer:d.ignoreDepthValues===!1,resolveStencilBuffer:d.ignoreDepthValues===!1,storeMultisampledDepthBuffer:d.ignoreDepthValues===!1,storeMultisampledStencilBuffer:d.ignoreDepthValues===!1})}else{let n={antialias:_.antialias,alpha:!0,depth:_.depth,stencil:_.stencil,framebufferScaleFactor:i};f=new XRWebGLLayer(r,t,n),r.updateRenderState({baseLayer:f}),e.setPixelRatio(1),e.setSize(f.framebufferWidth,f.framebufferHeight,!1),y=new Ci(f.framebufferWidth,f.framebufferHeight,{format:ut,type:Te,colorSpace:e.outputColorSpace,stencilBuffer:_.stencil,resolveDepthBuffer:f.ignoreDepthValues===!1,resolveStencilBuffer:f.ignoreDepthValues===!1,storeMultisampledDepthBuffer:f.ignoreDepthValues===!1,storeMultisampledStencilBuffer:f.ignoreDepthValues===!1})}y.isXRRenderTarget=!0,this.setFoveation(s),c=null,a=await r.requestReferenceSpace(o),te.setContext(r),te.start(),n.isPresenting=!0,n.dispatchEvent({type:`sessionstart`})}},this.getEnvironmentBlendMode=function(){if(r!==null)return r.environmentBlendMode},this.getDepthTexture=function(){return h.getDepthTexture()},this.updateCamera=function(e){if(r===null)return;let t=e.near,n=e.far;h.texture!==null&&(h.depthNear>0&&(t=h.depthNear),h.depthFar>0&&(n=h.depthFar)),O.near=E.near=T.near=t,O.far=E.far=T.far=n,(k!==O.near||A!==O.far)&&(r.updateRenderState({depthNear:O.near,depthFar:O.far}),k=O.near,A=O.far),O.layers.mask=e.layers.mask|6,T.layers.mask=O.layers.mask&-5,E.layers.mask=O.layers.mask&-3;let i=e.parent,a=O.cameras;ee(O,i);for(let e=0;e<a.length;e++)ee(a[e],i);O.projectionMatrix.copy(T.projectionMatrix),O.projectionMatrixInverse.copy(T.projectionMatrixInverse),w===null&&e.isPerspectiveCamera&&(w={camera:e,fov:e.fov,zoom:e.zoom}),function(e,t,n){n===null?e.matrix.copy(t.matrixWorld):(e.matrix.copy(n.matrixWorld),e.matrix.invert(),e.matrix.multiply(t.matrixWorld)),e.matrix.decompose(e.position,e.quaternion,e.scale),e.updateMatrixWorld(!0),e.projectionMatrix.copy(t.projectionMatrix),e.projectionMatrixInverse.copy(t.projectionMatrixInverse),e.isPerspectiveCamera&&(e.fov=ei*2*Math.atan(1/e.projectionMatrix.elements[5]),e.zoom=1)}(e,O,i)},this.getCamera=function(){return O},this.getFoveation=function(){if(d!==null||f!==null)return s},this.setFoveation=function(e){s=e,d!==null&&(d.fixedFoveation=e),f!==null&&f.fixedFoveation!==void 0&&(f.fixedFoveation=e)},this.hasDepthSensing=function(){return h.texture!==null},this.getDepthSensingMesh=function(){return h.getMesh(O)},this.getCameraTexture=function(e){return g[e]};let P=null,te=new nf;te.setAnimationLoop(function(t,i){if(l=i.getViewerPose(c||a),p=i,l!==null){let t=l.views;f!==null&&(e.setRenderTargetFramebuffer(y,f.framebuffer),e.setRenderTarget(y));let i=!1;t.length!==O.cameras.length&&(O.cameras.length=0,i=!0);for(let n=0;n<t.length;n++){let r=t[n],a=null;if(f!==null)a=f.getViewport(r);else{let t=u.getViewSubImage(d,r);a=t.viewport,n===0&&(e.setRenderTargetTextures(y,t.colorTexture,t.depthStencilTexture),e.setRenderTarget(y))}let o=D[n];o===void 0&&(o=new dd,o.layers.enable(n),o.viewport=new xi,D[n]=o),o.matrix.fromArray(r.transform.matrix),o.matrix.decompose(o.position,o.quaternion,o.scale),o.projectionMatrix.fromArray(r.projectionMatrix),o.projectionMatrixInverse.copy(o.projectionMatrix).invert(),o.viewport.set(a.x,a.y,a.width,a.height),n===0&&(O.matrix.copy(o.matrix),O.matrix.decompose(O.position,O.quaternion,O.scale)),i===!0&&O.cameras.push(o)}let a=r.enabledFeatures;if(a&&a.includes(`depth-sensing`)&&r.depthUsage==`gpu-optimized`&&m){u=n.getBinding();let e=u.getDepthInformation(t[0]);e&&e.isValid&&e.texture&&h.init(e,r.renderState)}if(a&&a.includes(`camera-access`)&&m){e.state.unbindTexture(),u=n.getBinding();for(let e=0;e<t.length;e++){let n=t[e].camera;if(n){let e=g[n];e||(e=new wl,g[n]=e);let t=u.getCameraImage(n);e.sourceTexture=t}}}}for(let e=0;e<b.length;e++){let t=x[e],n=b[e];t!==null&&n!==void 0&&n.update(t,i,c||a)}P&&P(t,i),i.detectedPlanes&&n.dispatchEvent({type:`planesdetected`,data:i}),p=null}),this.setAnimationLoop=function(e){P=e},this.dispose=function(){}}},y_=new Ei,b_=new q;b_.set(-1,0,0,0,1,0,0,0,1);function x_(e,t){function n(e,t){e.matrixAutoUpdate===!0&&e.updateMatrix(),t.value.copy(e.matrix)}function r(e,r){e.opacity.value=r.opacity,r.color&&e.diffuse.value.copy(r.color),r.emissive&&e.emissive.value.copy(r.emissive).multiplyScalar(r.emissiveIntensity),r.map&&(e.map.value=r.map,n(r.map,e.mapTransform)),r.alphaMap&&(e.alphaMap.value=r.alphaMap,n(r.alphaMap,e.alphaMapTransform)),r.bumpMap&&(e.bumpMap.value=r.bumpMap,n(r.bumpMap,e.bumpMapTransform),e.bumpScale.value=r.bumpScale,r.side===1&&(e.bumpScale.value*=-1)),r.normalMap&&(e.normalMap.value=r.normalMap,n(r.normalMap,e.normalMapTransform),e.normalScale.value.copy(r.normalScale),r.side===1&&e.normalScale.value.negate()),r.displacementMap&&(e.displacementMap.value=r.displacementMap,n(r.displacementMap,e.displacementMapTransform),e.displacementScale.value=r.displacementScale,e.displacementBias.value=r.displacementBias),r.emissiveMap&&(e.emissiveMap.value=r.emissiveMap,n(r.emissiveMap,e.emissiveMapTransform)),r.specularMap&&(e.specularMap.value=r.specularMap,n(r.specularMap,e.specularMapTransform)),r.alphaTest>0&&(e.alphaTest.value=r.alphaTest);let i=t.get(r),a=i.envMap,o=i.envMapRotation;a&&(e.envMap.value=a,e.envMapRotation.value.setFromMatrix4(y_.makeRotationFromEuler(o)).transpose(),a.isCubeTexture&&a.isRenderTargetTexture===!1&&e.envMapRotation.value.premultiply(b_),e.reflectivity.value=r.reflectivity,e.ior.value=r.ior,e.refractionRatio.value=r.refractionRatio),r.lightMap&&(e.lightMap.value=r.lightMap,e.lightMapIntensity.value=r.lightMapIntensity,n(r.lightMap,e.lightMapTransform)),r.aoMap&&(e.aoMap.value=r.aoMap,e.aoMapIntensity.value=r.aoMapIntensity,n(r.aoMap,e.aoMapTransform))}return{refreshFogUniforms:function(t,n){n.color.getRGB(t.fogColor.value,ru(e)),n.isFog?(t.fogNear.value=n.near,t.fogFar.value=n.far):n.isFogExp2&&(t.fogDensity.value=n.density)},refreshMaterialUniforms:function(e,i,a,o,s){i.isNodeMaterial?i.uniformsNeedUpdate=!1:i.isMeshBasicMaterial?r(e,i):i.isMeshLambertMaterial?(r(e,i),i.envMap&&(e.envMapIntensity.value=i.envMapIntensity)):i.isMeshToonMaterial?(r(e,i),function(e,t){t.gradientMap&&(e.gradientMap.value=t.gradientMap)}(e,i)):i.isMeshPhongMaterial?(r(e,i),function(e,t){e.specular.value.copy(t.specular),e.shininess.value=Math.max(t.shininess,1e-4)}(e,i),i.envMap&&(e.envMapIntensity.value=i.envMapIntensity)):i.isMeshStandardMaterial?(r(e,i),function(e,t){e.metalness.value=t.metalness,t.metalnessMap&&(e.metalnessMap.value=t.metalnessMap,n(t.metalnessMap,e.metalnessMapTransform)),e.roughness.value=t.roughness,t.roughnessMap&&(e.roughnessMap.value=t.roughnessMap,n(t.roughnessMap,e.roughnessMapTransform)),t.envMap&&(e.envMapIntensity.value=t.envMapIntensity)}(e,i),i.isMeshPhysicalMaterial&&function(e,t,r){e.ior.value=t.ior,t.diffuseRoughness>0&&(e.diffuseRoughness.value=t.diffuseRoughness,t.diffuseRoughnessMap&&(e.diffuseRoughnessMap.value=t.diffuseRoughnessMap,n(t.diffuseRoughnessMap,e.diffuseRoughnessMapTransform))),t.sheen>0&&(e.sheenColor.value.copy(t.sheenColor).multiplyScalar(t.sheen),e.sheenRoughness.value=t.sheenRoughness,t.sheenColorMap&&(e.sheenColorMap.value=t.sheenColorMap,n(t.sheenColorMap,e.sheenColorMapTransform)),t.sheenRoughnessMap&&(e.sheenRoughnessMap.value=t.sheenRoughnessMap,n(t.sheenRoughnessMap,e.sheenRoughnessMapTransform))),t.clearcoat>0&&(e.clearcoat.value=t.clearcoat,e.clearcoatRoughness.value=t.clearcoatRoughness,t.clearcoatMap&&(e.clearcoatMap.value=t.clearcoatMap,n(t.clearcoatMap,e.clearcoatMapTransform)),t.clearcoatRoughnessMap&&(e.clearcoatRoughnessMap.value=t.clearcoatRoughnessMap,n(t.clearcoatRoughnessMap,e.clearcoatRoughnessMapTransform)),t.clearcoatNormalMap&&(e.clearcoatNormalMap.value=t.clearcoatNormalMap,n(t.clearcoatNormalMap,e.clearcoatNormalMapTransform),e.clearcoatNormalScale.value.copy(t.clearcoatNormalScale),t.side===1&&e.clearcoatNormalScale.value.negate())),t.dispersion>0&&(e.dispersion.value=t.dispersion),t.retroreflectivity>0&&(e.retroreflectivity.value=t.retroreflectivity),t.iridescence>0&&(e.iridescence.value=t.iridescence,e.iridescenceIOR.value=t.iridescenceIOR,e.iridescenceThicknessMinimum.value=t.iridescenceThicknessMinimum,e.iridescenceThicknessMaximum.value=t.iridescenceThicknessMaximum,t.iridescenceMap&&(e.iridescenceMap.value=t.iridescenceMap,n(t.iridescenceMap,e.iridescenceMapTransform)),t.iridescenceThicknessMap&&(e.iridescenceThicknessMap.value=t.iridescenceThicknessMap,n(t.iridescenceThicknessMap,e.iridescenceThicknessMapTransform))),t.transmission>0&&(e.transmission.value=t.transmission,e.transmissionSamplerMap.value=r.texture,e.transmissionSamplerSize.value.set(r.width,r.height),t.transmissionMap&&(e.transmissionMap.value=t.transmissionMap,n(t.transmissionMap,e.transmissionMapTransform)),e.thickness.value=t.thickness,t.thicknessMap&&(e.thicknessMap.value=t.thicknessMap,n(t.thicknessMap,e.thicknessMapTransform)),e.attenuationDistance.value=t.attenuationDistance,e.attenuationColor.value.copy(t.attenuationColor)),t.anisotropy>0&&(e.anisotropyVector.value.set(t.anisotropy*Math.cos(t.anisotropyRotation),t.anisotropy*Math.sin(t.anisotropyRotation)),t.anisotropyMap&&(e.anisotropyMap.value=t.anisotropyMap,n(t.anisotropyMap,e.anisotropyMapTransform))),e.specularIntensity.value=t.specularIntensity,e.specularColor.value.copy(t.specularColor),t.specularColorMap&&(e.specularColorMap.value=t.specularColorMap,n(t.specularColorMap,e.specularColorMapTransform)),t.specularIntensityMap&&(e.specularIntensityMap.value=t.specularIntensityMap,n(t.specularIntensityMap,e.specularIntensityMapTransform))}(e,i,s)):i.isMeshMatcapMaterial?(r(e,i),function(e,t){t.matcap&&(e.matcap.value=t.matcap)}(e,i)):i.isMeshDepthMaterial?r(e,i):i.isMeshDistanceMaterial?(r(e,i),function(e,n){let r=t.get(n).light;e.referencePosition.value.setFromMatrixPosition(r.matrixWorld),e.nearDistance.value=r.shadow.camera.near,e.farDistance.value=r.shadow.camera.far}(e,i)):i.isMeshNormalMaterial?r(e,i):i.isLineBasicMaterial?(function(e,t){e.diffuse.value.copy(t.color),e.opacity.value=t.opacity,t.map&&(e.map.value=t.map,n(t.map,e.mapTransform))}(e,i),i.isLineDashedMaterial&&function(e,t){e.dashSize.value=t.dashSize,e.totalSize.value=t.dashSize+t.gapSize,e.scale.value=t.scale}(e,i)):i.isPointsMaterial?function(e,t,r,i){e.diffuse.value.copy(t.color),e.opacity.value=t.opacity,e.size.value=t.size*r,e.scale.value=i*.5,t.map&&(e.map.value=t.map,n(t.map,e.uvTransform)),t.alphaMap&&(e.alphaMap.value=t.alphaMap,n(t.alphaMap,e.alphaMapTransform)),t.alphaTest>0&&(e.alphaTest.value=t.alphaTest)}(e,i,a,o):i.isSpriteMaterial?function(e,t){e.diffuse.value.copy(t.color),e.opacity.value=t.opacity,e.rotation.value=t.rotation,t.map&&(e.map.value=t.map,n(t.map,e.mapTransform)),t.alphaMap&&(e.alphaMap.value=t.alphaMap,n(t.alphaMap,e.alphaMapTransform)),t.alphaTest>0&&(e.alphaTest.value=t.alphaTest)}(e,i):i.isShadowMaterial?(e.color.value.copy(i.color),e.opacity.value=i.opacity):i.isShaderMaterial&&(i.uniformsNeedUpdate=!1)}}}function S_(e,t,n,r){let i={},a={};function o(t,n,r,i){if(function(e,t,n,r){let i=e.value,a=t+`_`+n;if(Array.isArray(i)){r[a]===void 0&&(r[a]=[]);let e=r[a],t=!1;for(let n=0;n<i.length;n++)c(i[n],e,n)===!0&&(t=!0);return t}return c(i,r,a)}(t,n,r,i)===!0){let n=t.__offset,r=t.value;if(Array.isArray(r)){let e=0;for(let n=0;n<r.length;n++){let i=r[n],a=l(i,!0);s(i,t.__data,e),e+=a.storage/Float32Array.BYTES_PER_ELEMENT}}else s(r,t.__data,0);e.bufferSubData(e.UNIFORM_BUFFER,n,t.__data)}}function s(e,t,n){typeof e==`number`||typeof e==`boolean`?t[n]=e:e.isMatrix3?(t[n]=e.elements[0],t[n+1]=e.elements[1],t[n+2]=e.elements[2],t[n+3]=0,t[n+4]=e.elements[3],t[n+5]=e.elements[4],t[n+6]=e.elements[5],t[n+7]=0,t[n+8]=e.elements[6],t[n+9]=e.elements[7],t[n+10]=e.elements[8],t[n+11]=0):ArrayBuffer.isView(e)?t.set(e.subarray(0,t.length-n),n):e.toArray(t,n)}function c(e,t,n){if(t[n]===void 0)return t[n]=typeof e==`number`||typeof e==`boolean`?e:ArrayBuffer.isView(e)?e.slice():e.clone(),!0;{let r=t[n];if(typeof e==`number`||typeof e==`boolean`){if(r!==e)return t[n]=e,!0}else if(ArrayBuffer.isView(e))return!0;else if(r.equals(e)===!1)return r.copy(e),!0}return!1}function l(e,t){let n={boundary:0,storage:0};return typeof e==`number`||typeof e==`boolean`?(n.boundary=4,n.storage=4):e.isVector2?(n.boundary=8,n.storage=8):e.isVector3||e.isColor?(n.boundary=16,n.storage=12):e.isVector4?(n.boundary=16,n.storage=16):e.isMatrix3?(n.boundary=16,n.storage=48):e.isMatrix4?(n.boundary=16,n.storage=64):e.isTexture?H(`WebGLRenderer: Texture samplers can not be part of an uniforms group.`):ArrayBuffer.isView(e)?(n.boundary=16,n.storage=e.byteLength):H(`WebGLRenderer: Unsupported uniform value type.`,e),t===!0&&(n.boundary=16,n.storage=Math.ceil(n.storage/16)*16),n}function u(t){let n=t.target;n.removeEventListener(`dispose`,u),e.deleteBuffer(i[n.id]),delete i[n.id],delete a[n.id]}return{bind:function(e,t){let n=t.program;r.uniformBlockBinding(e,n,i[e.id])},update:function(n,s){let c=i[n.id];c===void 0&&(function(e){let t=e.uniforms,n=0;for(let e=0,r=t.length;e<r;e++){let r=Array.isArray(t[e])?t[e]:[t[e]];for(let i=0,a=r.length;i<a;i++){let a=r[i],o=Array.isArray(a.value)?a.value:[a.value],s=Array.isArray(t[e])||Array.isArray(a.value),c=n;for(let e=0,t=o.length;e<t;e++){let t=l(o[e],s),r=n%16,i=r%t.boundary,a=r+i;n+=i,a!==0&&16-a<t.storage&&(n+=16-a),e===0&&(c=n),n+=t.storage}a.__data=new(a.type===`int`?Int32Array:a.type===`uint`?Uint32Array:Float32Array)((n-c)/Float32Array.BYTES_PER_ELEMENT),a.__offset=c}}let r=n%16;return r>0&&(n+=16-r),e.__size=n,e.__cache={},this}(n),c=function(t){let n=e.createBuffer(),r=t.__size,i=t.usage;return e.bindBuffer(e.UNIFORM_BUFFER,n),e.bufferData(e.UNIFORM_BUFFER,r,i),e.bindBuffer(e.UNIFORM_BUFFER,null),n}(n),i[n.id]=c,n.addEventListener(`dispose`,u));let d=s.program;r.updateUBOMapping(n,d);let f=t.render.frame;a[n.id]!==f&&(function(t){let n=i[t.id],r=t.uniforms,a=t.__cache;e.bindBuffer(e.UNIFORM_BUFFER,n);for(let e=0,t=r.length;e<t;e++){let t=r[e];if(Array.isArray(t))for(let n=0,r=t.length;n<r;n++)o(t[n],e,n,a);else o(t,e,0,a)}e.bindBuffer(e.UNIFORM_BUFFER,null)}(n),a[n.id]=f)},dispose:function(){for(let t in i)e.deleteBuffer(i[t]);i={},a={}}}}var C_=new Uint16Array([12469,15057,12620,14925,13266,14620,13807,14376,14323,13990,14545,13625,14713,13328,14840,12882,14931,12528,14996,12233,15039,11829,15066,11525,15080,11295,15085,10976,15082,10705,15073,10495,13880,14564,13898,14542,13977,14430,14158,14124,14393,13732,14556,13410,14702,12996,14814,12596,14891,12291,14937,11834,14957,11489,14958,11194,14943,10803,14921,10506,14893,10278,14858,9960,14484,14039,14487,14025,14499,13941,14524,13740,14574,13468,14654,13106,14743,12678,14818,12344,14867,11893,14889,11509,14893,11180,14881,10751,14852,10428,14812,10128,14765,9754,14712,9466,14764,13480,14764,13475,14766,13440,14766,13347,14769,13070,14786,12713,14816,12387,14844,11957,14860,11549,14868,11215,14855,10751,14825,10403,14782,10044,14729,9651,14666,9352,14599,9029,14967,12835,14966,12831,14963,12804,14954,12723,14936,12564,14917,12347,14900,11958,14886,11569,14878,11247,14859,10765,14828,10401,14784,10011,14727,9600,14660,9289,14586,8893,14508,8533,15111,12234,15110,12234,15104,12216,15092,12156,15067,12010,15028,11776,14981,11500,14942,11205,14902,10752,14861,10393,14812,9991,14752,9570,14682,9252,14603,8808,14519,8445,14431,8145,15209,11449,15208,11451,15202,11451,15190,11438,15163,11384,15117,11274,15055,10979,14994,10648,14932,10343,14871,9936,14803,9532,14729,9218,14645,8742,14556,8381,14461,8020,14365,7603,15273,10603,15272,10607,15267,10619,15256,10631,15231,10614,15182,10535,15118,10389,15042,10167,14963,9787,14883,9447,14800,9115,14710,8665,14615,8318,14514,7911,14411,7507,14279,7198,15314,9675,15313,9683,15309,9712,15298,9759,15277,9797,15229,9773,15166,9668,15084,9487,14995,9274,14898,8910,14800,8539,14697,8234,14590,7790,14479,7409,14367,7067,14178,6621,15337,8619,15337,8631,15333,8677,15325,8769,15305,8871,15264,8940,15202,8909,15119,8775,15022,8565,14916,8328,14804,8009,14688,7614,14569,7287,14448,6888,14321,6483,14088,6171,15350,7402,15350,7419,15347,7480,15340,7613,15322,7804,15287,7973,15229,8057,15148,8012,15046,7846,14933,7611,14810,7357,14682,7069,14552,6656,14421,6316,14251,5948,14007,5528,15356,5942,15356,5977,15353,6119,15348,6294,15332,6551,15302,6824,15249,7044,15171,7122,15070,7050,14949,6861,14818,6611,14679,6349,14538,6067,14398,5651,14189,5311,13935,4958,15359,4123,15359,4153,15356,4296,15353,4646,15338,5160,15311,5508,15263,5829,15188,6042,15088,6094,14966,6001,14826,5796,14678,5543,14527,5287,14377,4985,14133,4586,13869,4257,15360,1563,15360,1642,15358,2076,15354,2636,15341,3350,15317,4019,15273,4429,15203,4732,15105,4911,14981,4932,14836,4818,14679,4621,14517,4386,14359,4156,14083,3795,13808,3437,15360,122,15360,137,15358,285,15355,636,15344,1274,15322,2177,15281,2765,15215,3223,15120,3451,14995,3569,14846,3567,14681,3466,14511,3305,14344,3121,14037,2800,13753,2467,15360,0,15360,1,15359,21,15355,89,15346,253,15325,479,15287,796,15225,1148,15133,1492,15008,1749,14856,1882,14685,1886,14506,1783,14324,1608,13996,1398,13702,1183]),w_=null,T_=class{constructor(e={}){let{canvas:t=function(){let e=vr(`canvas`);return e.style.display=`block`,e}(),context:n=null,depth:r=!0,stencil:i=!1,alpha:a=!1,antialias:o=!1,premultipliedAlpha:s=!0,preserveDrawingBuffer:c=!1,powerPreference:l=`default`,failIfMajorPerformanceCaveat:u=!1,reversedDepthBuffer:d=!1,outputBufferType:f=Te}=e;this.isWebGLRenderer=!0;let p;if(n!==null){if(typeof WebGLRenderingContext<`u`&&n instanceof WebGLRenderingContext)throw Error(`THREE.WebGLRenderer: WebGL 1 is not supported since r163.`);p=n.getContextAttributes().alpha}else p=a;let m=f,h=new Set([_t,gt,mt]),g=new Set([Te,nt,tt,st,at,ot]),_=new Uint32Array(4),v=new Int32Array(4),y={textures:[],min:[],max:[],resolution:[],intensity:[]},b=null,x=null,S=[],C=[],w=null;this.domElement=t,this.debug={checkShaderErrors:!0,diagnostics:{keywords:!1},onShaderError:null},this.autoClear=!0,this.autoClearColor=!0,this.autoClearDepth=!0,this.autoClearStencil=!0,this.sortObjects=!0,this.clippingPlanes=[],this.localClippingEnabled=!1,this.toneMapping=0,this.toneMappingExposure=1,this.transmissionResolutionScale=1;let T=this,E=!1,D=null,O=null,k=null,A=null;this._outputColorSpace=lr;let j=0,M=0,N=null,ee=-1,P=null,te=new xi,F=new xi,ne=null,re=new Y(0),ie=0,I=t.width,L=t.height,ae=1,oe=null,se=null,ce=new xi(0,0,I,L),le=new xi(0,0,I,L),ue=!1,de=new vl,fe=new bl,pe=!1,me=!1,he=new Ei,ge=new K,_e=new xi,ye={background:null,fog:null,environment:null,overrideMaterial:null,isScene:!0},be=!1;function xe(){return N===null?ae:1}let R=n;function Ce(e,n){return t.getContext(e,n)}let Ee,et,z,rt,B,V,ct,lt,ut,dt,ft,pt,vt,yt,bt,xt,St,Ct,wt,Tt,Et,en,tn;try{let e={alpha:!0,depth:r,stencil:i,antialias:o,premultipliedAlpha:s,preserveDrawingBuffer:c,powerPreference:l,failIfMajorPerformanceCaveat:u};if(`setAttribute`in t&&t.setAttribute(`data-engine`,`three.js r188`),t.addEventListener(`webglcontextlost`,an,!1),t.addEventListener(`webglcontextrestored`,on,!1),t.addEventListener(`webglcontextcreationerror`,sn,!1),R===null){let t=`webgl2`;if((R=Ce(t,e))===null)throw Ce(t)?Error(`THREE.WebGLRenderer: Error creating WebGL context with your selected attributes.`):Error(`THREE.WebGLRenderer: Error creating WebGL context.`)}nn()}catch(e){throw t.removeEventListener(`webglcontextlost`,an,!1),t.removeEventListener(`webglcontextrestored`,on,!1),t.removeEventListener(`webglcontextcreationerror`,sn,!1),U(`WebGLRenderer: `+e.message),e}function nn(){Ee=new sp(R),Ee.init(),Et=new m_(R,Ee),et=new Sf(R,Ee,e,Et),z=new f_(R,Ee),et.reversedDepthBuffer&&d&&z.buffers.depth.setReversed(!0),O=R.createFramebuffer(),k=R.createFramebuffer(),A=R.createFramebuffer(),rt=new up(R),B=new bg,V=new p_(R,Ee,z,B,et,Et,rt),ct=new op(T),lt=new rf(R),en=new bf(R,lt),ut=new cp(R,lt,rt,en),dt=new fp(R,ut,lt,en,rt),Ct=new dp(R,et,V),bt=new Cf(B),ft=new yg(T,ct,Ee,et,en,bt),pt=new x_(T,B),vt=new wg,yt=new r_(Ee),St=new yf(T,ct,z,dt,p,s),xt=new d_(T,dt,et),tn=new S_(R,rt,et,z),wt=new xf(R,Ee,rt),Tt=new lp(R,Ee,rt),rt.programs=ft.programs,T.capabilities=et,T.extensions=Ee,T.properties=B,T.renderLists=vt,T.shadowMap=xt,T.state=z,T.info=rt}m!==1009&&(w=new mp(m,t.width,t.height,o,r,i));let rn=new v_(T,R);function an(e){e.preventDefault(),br(`WebGLRenderer: Context Lost.`),E=!0}function on(){br(`WebGLRenderer: Context Restored.`),E=!1;let e=rt.autoReset,t=xt.enabled,n=xt.autoUpdate,r=xt.needsUpdate,i=xt.type;nn(),rt.autoReset=e,xt.enabled=t,xt.autoUpdate=n,xt.needsUpdate=r,xt.type=i}function sn(e){U(`WebGLRenderer: A WebGL context could not be created. Reason: `,e.statusMessage)}function cn(e){let t=e.target;t.removeEventListener(`dispose`,cn),function(e){(function(e){let t=B.get(e).programs;t!==void 0&&(t.forEach(function(e){ft.releaseProgram(e)}),e.isShaderMaterial||e.isNodeMaterial)&&ft.releaseShaderCache(e)})(e),B.remove(e)}(t)}function ln(e,t,n,r){D!==null&&e.isNodeMaterial&&D.setObject(r,e),pe===!0&&bt.setState(e,n,!1),e.transparent===!0&&e.side===2&&e.forceSinglePass===!1?(e.side=1,e.needsUpdate=!0,bn(e,t,r),e.side=0,e.needsUpdate=!0,bn(e,t,r),e.side=2):bn(e,t,r)}this.xr=rn,this.getContext=function(){return R},this.getContextAttributes=function(){return R.getContextAttributes()},this.forceContextLoss=function(){let e=Ee.get(`WEBGL_lose_context`);e&&e.loseContext()},this.forceContextRestore=function(){let e=Ee.get(`WEBGL_lose_context`);e&&e.restoreContext()},this.getPixelRatio=function(){return ae},this.setPixelRatio=function(e){e!==void 0&&e!==ae&&(ae=e,this.setSize(I,L,!1))},this.getSize=function(e){return e.set(I,L)},this.setSize=function(e,n,r=!0){rn.isPresenting?H(`WebGLRenderer: Can't change size while VR device is presenting.`):(I=e,L=n,t.width=Math.floor(e*ae),t.height=Math.floor(n*ae),r===!0&&(t.style.width=e+`px`,t.style.height=n+`px`),w!==null&&w.setSize(t.width,t.height),this.setViewport(0,0,e,n))},this.getDrawingBufferSize=function(e){return e.set(I*ae,L*ae).floor()},this.setDrawingBufferSize=function(e,n,r){I=e,L=n,ae=r,t.width=Math.floor(e*r),t.height=Math.floor(n*r),w!==null&&w.setSize(t.width,t.height),this.setViewport(0,0,e,n)},this.setEffects=function(e){if(m===1009)U(`WebGLRenderer: setEffects() requires outputBufferType set to HalfFloatType or FloatType.`);else{if(e){for(let t=0;t<e.length;t++)if(e[t].isOutputPass===!0){H(`WebGLRenderer: OutputPass is not needed in setEffects(). Tone mapping and color space conversion are applied automatically.`);break}}w.setEffects(e||[])}},this.getCurrentViewport=function(e){return e.copy(te)},this.getViewport=function(e){return e.copy(ce)},this.setViewport=function(e,t,n,r){e.isVector4?ce.set(e.x,e.y,e.z,e.w):ce.set(e,t,n,r),z.viewport(te.copy(ce).multiplyScalar(xe()).round())},this.getScissor=function(e){return e.copy(le)},this.setScissor=function(e,t,n,r){e.isVector4?le.set(e.x,e.y,e.z,e.w):le.set(e,t,n,r),z.scissor(F.copy(le).multiplyScalar(xe()).round())},this.getScissorTest=function(){return ue},this.setScissorTest=function(e){z.setScissorTest(ue=e)},this.setOpaqueSort=function(e){oe=e},this.setTransparentSort=function(e){se=e},this.getClearColor=function(e){return e.copy(St.getClearColor())},this.setClearColor=function(){St.setClearColor(...arguments)},this.getClearAlpha=function(){return St.getClearAlpha()},this.setClearAlpha=function(){St.setClearAlpha(...arguments)},this.clear=function(e=!0,t=!0,n=!0){let r=0;if(e){let e=!1;if(N!==null){let t=N.texture.format;e=h.has(t)}if(e){let e=N.texture.type,t=g.has(e),n=St.getClearColor(),r=St.getClearAlpha(),i=n.r,a=n.g,o=n.b;t?(_[0]=i,_[1]=a,_[2]=o,_[3]=r,R.clearBufferuiv(R.COLOR,0,_)):(v[0]=i,v[1]=a,v[2]=o,v[3]=r,R.clearBufferiv(R.COLOR,0,v))}else r|=R.COLOR_BUFFER_BIT}t&&(r|=R.DEPTH_BUFFER_BIT,this.state.buffers.depth.setMask(!0)),n&&(r|=R.STENCIL_BUFFER_BIT,this.state.buffers.stencil.setMask(0xffffffff)),r!==0&&R.clear(r)},this.clearColor=function(){this.clear(!0,!1,!1)},this.clearDepth=function(){this.clear(!1,!0,!1)},this.clearStencil=function(){this.clear(!1,!1,!0)},this.setNodesHandler=function(e){e.setRenderer(this),D=e},this.dispose=function(){t.removeEventListener(`webglcontextlost`,an,!1),t.removeEventListener(`webglcontextrestored`,on,!1),t.removeEventListener(`webglcontextcreationerror`,sn,!1),w!==null&&w.dispose(),St.dispose(),vt.dispose(),yt.dispose(),V.dispose(),B.dispose(),ct.dispose(),dt.dispose(),ut.dispose(),en.dispose(),tn.dispose(),ft.dispose(),rn.dispose(),rn.removeEventListener(`sessionstart`,dn),rn.removeEventListener(`sessionend`,fn),pn.stop()},this.renderBufferDirect=function(e,t,n,r,i,a){t===null&&(t=ye);let o=i.isMesh&&i.matrixWorld.determinantAffine()<0,s=function(e,t,n,r,i){t.isScene!==!0&&(t=ye),V.resetTextureUnits();let a=t.fog,o=r.isMeshStandardMaterial||r.isMeshLambertMaterial||r.isMeshPhongMaterial?t.environment:null,s=N===null?T.outputColorSpace:N.isXRRenderTarget===!0?N.texture.colorSpace:J.workingColorSpace,c=r.isMeshStandardMaterial||r.isMeshLambertMaterial&&!r.envMap||r.isMeshPhongMaterial&&!r.envMap,l=ct.get(r.envMap||o,c),u=r.vertexColors===!0&&!!n.attributes.color&&n.attributes.color.itemSize===4,d=!!n.attributes.tangent&&(!!r.normalMap||r.anisotropy>0),f=!!n.morphAttributes.position,p=!!n.morphAttributes.normal,m=!!n.morphAttributes.color,h=0;r.toneMapped&&(N===null||N.isXRRenderTarget===!0)&&(h=T.toneMapping);let g=n.morphAttributes.position||n.morphAttributes.normal||n.morphAttributes.color,_=g===void 0?0:g.length,v=B.get(r),b=x.state.lights;if(pe===!0&&(me===!0||e!==P)){let t=e===P&&r.id===ee;bt.setState(r,e,t)}let S=!1,C=!1;r.version===v.__version?v.needsLights&&v.lightsStateVersion!==b.state.version||i.isBatchedMesh&&v.batching===!1||!i.isBatchedMesh&&v.batching===!0||i.isBatchedMesh&&v.batchingColor===!0&&i._colorsTexture===null||i.isBatchedMesh&&v.batchingColor===!1&&i._colorsTexture!==null||i.isInstancedMesh&&v.instancing===!1||!i.isInstancedMesh&&v.instancing===!0||i.isSkinnedMesh&&v.skinning===!1||!i.isSkinnedMesh&&v.skinning===!0||i.isInstancedMesh&&v.instancingColor===!0&&i.instanceColor===null||i.isInstancedMesh&&v.instancingColor===!1&&i.instanceColor!==null||i.isInstancedMesh&&v.instancingMorph===!0&&i.morphTexture===null||i.isInstancedMesh&&v.instancingMorph===!1&&i.morphTexture!==null?S=!0:v.envMap===l?r.fog===!0&&v.fog!==a||v.numClippingPlanes!==void 0&&(v.numClippingPlanes!==bt.numPlanes||v.numIntersection!==bt.numIntersection)?S=!0:v.vertexAlphas===u&&v.vertexTangents===d&&v.morphTargets===f&&v.morphNormals===p&&v.morphColors===m&&v.morphTargetsCount===_&&v.numLightProbeGrids===yn(x.state.lightProbeGridArray)?(v.outputColorSpace!==s||v.toneMapping!==h)&&(C=!0):S=!0:S=!0:(S=!0,v.__version=r.version);let w=v.currentProgram;(S===!0||C===!0)&&(w=C===!0?function(e,t,n,r,i){let a=B.get(e),o=a.currentProgram.id+`,`+r+`,`+i,s=a.programVariants.get(o);return s===void 0?(s=bn(e,t,n),a.programVariants.set(o,s)):(a.currentProgram=s,a.uniformsList=null,a.outputColorSpace=r,a.toneMapping=i),s}(r,t,i,s,h):bn(r,t,i),D&&r.isNodeMaterial&&D.onUpdateProgram(r,w,v));let E=!1,O=!1,k=!1,A=w.getUniforms(),j=v.uniforms;if(z.useProgram(w.program)&&(k=O=E=!0),r.id!==ee&&(ee=r.id,O=!0),E||P!==e){z.buffers.depth.getReversed()&&e.reversedDepth!==!0&&(e._reversedDepth=!0,e.updateProjectionMatrix()),A.setValue(R,`projectionMatrix`,e.projectionMatrix),A.setValue(R,`viewMatrix`,e.matrixWorldInverse);let t=A.map.cameraPosition;t!==void 0&&t.setValue(R,ge.setFromMatrixPosition(e.matrixWorld)),et.logarithmicDepthBuffer&&A.setValue(R,`logDepthBufFC`,2/(Math.log(e.far+1)/Math.LN2)),(r.isMeshPhongMaterial||r.isMeshToonMaterial||r.isMeshLambertMaterial||r.isMeshBasicMaterial||r.isMeshStandardMaterial||r.isShaderMaterial)&&A.setValue(R,`isOrthographic`,e.isOrthographicCamera===!0),P!==e&&(P=e,k=O=!0)}if(v.needsLights&&(b.state.sunShadowMap.length>0&&A.setValue(R,`sunShadowMap`,b.state.sunShadowMap,V),b.state.directionalShadowMap.length>0&&A.setValue(R,`directionalShadowMap`,b.state.directionalShadowMap,V),b.state.spotShadowMap.length>0&&A.setValue(R,`spotShadowMap`,b.state.spotShadowMap,V),b.state.pointShadowMap.length>0&&A.setValue(R,`pointShadowMap`,b.state.pointShadowMap,V)),i.isSkinnedMesh){A.setOptional(R,i,`bindMatrix`),A.setOptional(R,i,`bindMatrixInverse`);let e=i.skeleton;e&&(e.boneTexture===null&&e.computeBoneTexture(),A.setValue(R,`boneTexture`,e.boneTexture,V))}i.isBatchedMesh&&(A.setOptional(R,i,`batchingTexture`),A.setValue(R,`batchingTexture`,i._matricesTexture,V),A.setOptional(R,i,`batchingIdTexture`),A.setValue(R,`batchingIdTexture`,i._indirectTexture,V),A.setOptional(R,i,`batchingColorTexture`),i._colorsTexture!==null&&A.setValue(R,`batchingColorTexture`,i._colorsTexture,V));let M=n.morphAttributes;if((M.position!==void 0||M.normal!==void 0||M.color!==void 0)&&Ct.update(i,n,w),(O||v.receiveShadow!==i.receiveShadow)&&(v.receiveShadow=i.receiveShadow,A.setValue(R,`receiveShadow`,i.receiveShadow)),(r.isMeshStandardMaterial||r.isMeshLambertMaterial||r.isMeshPhongMaterial)&&r.envMap===null&&t.environment!==null&&(j.envMapIntensity.value=t.environmentIntensity),j.dfgLUT!==void 0&&(j.dfgLUT.value=(w_===null&&(w_=new pl(C_,16,16,ht,it),w_.name=`DFG_LUT`,w_.minFilter=Se,w_.magFilter=Se,w_.wrapS=ve,w_.wrapT=ve,w_.generateMipmaps=!1,w_.needsUpdate=!0),w_)),O){if(A.setValue(R,`toneMappingExposure`,T.toneMappingExposure),v.needsLights&&function(e,t){e.ambientLightColor.needsUpdate=t,e.sunLights.needsUpdate=t,e.sunLightShadows.needsUpdate=t,e.directionalLights.needsUpdate=t,e.directionalLightShadows.needsUpdate=t,e.pointLights.needsUpdate=t,e.pointLightShadows.needsUpdate=t,e.spotLights.needsUpdate=t,e.spotLightShadows.needsUpdate=t,e.rectAreaLights.needsUpdate=t,e.hemisphereLights.needsUpdate=t}(j,k),a&&r.fog===!0&&pt.refreshFogUniforms(j,a),pt.refreshMaterialUniforms(j,r,ae,L,x.state.transmissionRenderTarget[e.id]),v.needsLights&&v.numLightProbeGrids>0){let e=y,t=0;for(let n of x.state.lightProbeGridArray)n.texture!==null&&(e.textures[t]=n.texture,e.min[t]=n.boundingBox.min,e.max[t]=n.boundingBox.max,e.resolution[t]=n.resolution,e.intensity[t]=n.intensity,t++);for(let n in e)e[n].length=t;j.probesSH.value=e.textures,j.probesMin.value=e.min,j.probesMax.value=e.max,j.probesResolution.value=e.resolution,j.probesIntensity.value=e.intensity}xh.upload(R,xn(v),j,V)}if(r.isShaderMaterial&&r.uniformsNeedUpdate===!0&&(xh.upload(R,xn(v),j,V),r.uniformsNeedUpdate=!1),r.isSpriteMaterial&&A.setValue(R,`center`,i.center),A.setValue(R,`modelViewMatrix`,i.modelViewMatrix),A.setValue(R,`normalMatrix`,i.normalMatrix),A.setValue(R,`modelMatrix`,i.matrixWorld),r.uniformsGroups!==void 0){let e=r.uniformsGroups;for(let t=0,n=e.length;t<n;t++){let n=e[t];tn.update(n,w),tn.bind(n,w)}}return w}(e,t,n,r,i);z.setMaterial(r,o);let c=n.index,l=1;if(r.wireframe===!0){if((c=ut.getWireframeAttribute(n))===void 0)return;l=2}let u=n.drawRange,d=n.attributes.position,f=u.start*l,p=(u.start+u.count)*l;a!==null&&(f=Math.max(f,a.start*l),p=Math.min(p,(a.start+a.count)*l)),c===null?d!=null&&(f=Math.max(f,0),p=Math.min(p,d.count)):(f=Math.max(f,0),p=Math.min(p,c.count));let m=p-f;if(m<0||m===1/0)return;en.setup(i,r,s,n,c);let h,g=wt;if(c!==null&&(h=lt.get(c),(g=Tt).setIndex(h)),i.isMesh)r.wireframe===!0?(z.setLineWidth(r.wireframeLinewidth*xe()),g.setMode(R.LINES)):g.setMode(R.TRIANGLES);else if(i.isLine){let e=r.linewidth;e===void 0&&(e=1),z.setLineWidth(e*xe()),i.isLineSegments?g.setMode(R.LINES):i.isLineLoop?g.setMode(R.LINE_LOOP):g.setMode(R.LINE_STRIP)}else i.isPoints?g.setMode(R.POINTS):i.isSprite&&g.setMode(R.TRIANGLES);if(i.isBatchedMesh){if(Ee.get(`WEBGL_multi_draw`))g.renderMultiDraw(i._multiDrawStarts,i._multiDrawCounts,i._multiDrawCount);else{let e=i._multiDrawStarts,t=i._multiDrawCounts,n=i._multiDrawCount,a=c?lt.get(c).bytesPerElement:1,o=B.get(r).currentProgram.getUniforms();for(let r=0;r<n;r++)o.setValue(R,`_gl_DrawID`,r),g.render(e[r]/a,t[r])}}else if(i.isInstancedMesh)g.renderInstances(f,m,i.count);else if(n.isInstancedBufferGeometry){let e=n._maxInstanceCount===void 0?1/0:n._maxInstanceCount,t=Math.min(n.instanceCount,e);g.renderInstances(f,m,t)}else g.render(f,m)},this.compile=function(e,t,n=null){n===null&&(n=e),D!==null&&D.renderStart(e,t,n),x=yt.get(n),x.init(t),C.push(x),n.traverseVisible(function(e){e.isLight&&e.layers.test(t.layers)&&(x.pushLight(e),e.castShadow&&x.pushShadow(e))}),e!==n&&e.traverseVisible(function(e){e.isLight&&e.layers.test(t.layers)&&(x.pushLight(e),e.castShadow&&x.pushShadow(e))}),x.setupLights(),D!==null&&D.updateLights(x.state.lightsArray),me=this.localClippingEnabled,(pe=bt.init(this.clippingPlanes,me))===!0&&bt.setGlobalState(this.clippingPlanes,t),D!==null&&xt.render(x.state.shadowsArray,n,t);let r=new Set;return e.traverse(function(e){if(!(e.isMesh||e.isPoints||e.isLine||e.isSprite))return;let i=e.material;if(i){if(Array.isArray(i))for(let a=0;a<i.length;a++){let o=i[a];ln(o,n,t,e),r.add(o)}else ln(i,n,t,e),r.add(i)}}),x=C.pop(),D!==null&&D.renderEnd(),r},this.compileAsync=function(e,t,n=null){let r=this.compile(e,t,n);return new Promise(t=>{function n(){r.forEach(function(e){let t=B.get(e).currentProgram;(t===void 0||t.isReady())&&r.delete(e)}),r.size===0?t(e):setTimeout(n,10)}Ee.get(`KHR_parallel_shader_compile`)===null?setTimeout(n,10):n()})};let un=null;function dn(){pn.stop()}function fn(){pn.start()}let pn=new nf;function mn(e,t,n,r){if(e.visible===!1)return;if(e.layers.test(t.layers)){if(e.isGroup)n=e.renderOrder;else if(e.isLOD)e.autoUpdate===!0&&e.update(t);else if(e.isLight)x.pushLight(e),e.castShadow&&x.pushShadow(e);else if(e.isSprite){let i=t.isArrayCamera?fe:de;if(!e.frustumCulled||e.intersectsFrustum(i)){r&&_e.setFromMatrixPosition(e.matrixWorld).applyMatrix4(he);let i=dt.update(e),a=e.material;a.visible&&b.push(e,i,a,n,_e.z,null,t)}}else if(e.isMesh||e.isLine||e.isPoints){let i=t.isArrayCamera?fe:de;if(!e.frustumCulled||e.intersectsFrustum(i)){let i=dt.update(e),a=e.material;if(r&&(e.boundingSphere===void 0?(i.boundingSphere===null&&i.computeBoundingSphere(),_e.copy(i.boundingSphere.center)):(e.boundingSphere===null&&e.computeBoundingSphere(),_e.copy(e.boundingSphere.center)),_e.applyMatrix4(e.matrixWorld).applyMatrix4(he)),Array.isArray(a)){let r=i.groups;for(let o=0,s=r.length;o<s;o++){let s=r[o],c=a[s.materialIndex];c&&c.visible&&b.push(e,i,c,n,_e.z,s,t)}}else a.visible&&b.push(e,i,a,n,_e.z,null,t)}}}let i=e.children;for(let e=0,a=i.length;e<a;e++)mn(i[e],t,n,r)}function hn(e,t,n,r){let{opaque:i,transmissive:a,transparent:o}=e;x.setupLightsView(n),pe===!0&&bt.setGlobalState(T.clippingPlanes,n),r&&z.viewport(te.copy(r)),i.length>0&&_n(i,t,n),a.length>0&&_n(a,t,n),o.length>0&&_n(o,t,n),z.buffers.depth.setTest(!0),z.buffers.depth.setMask(!0),z.buffers.color.setMask(!0),z.setPolygonOffset(!1)}function gn(e,t,n,r){if((n.isScene===!0?n.overrideMaterial:null)!==null)return;if(x.state.transmissionRenderTarget[r.id]===void 0){let e=Ee.has(`EXT_color_buffer_half_float`)||Ee.has(`EXT_color_buffer_float`);x.state.transmissionRenderTarget[r.id]=new Ci(1,1,{generateMipmaps:!0,type:e?it:Te,minFilter:we,samples:Math.max(4,et.samples),stencilBuffer:i,resolveDepthBuffer:!1,resolveStencilBuffer:!1,storeMultisampledDepthBuffer:!1,storeMultisampledStencilBuffer:!1,colorSpace:J.workingColorSpace})}let a=x.state.transmissionRenderTarget[r.id],o=r.viewport||te;a.setSize(o.z*T.transmissionResolutionScale,o.w*T.transmissionResolutionScale);let s=T.getRenderTarget(),c=T.getActiveCubeFace(),l=T.getActiveMipmapLevel();T.setRenderTarget(a),T.getClearColor(re),(ie=T.getClearAlpha())<1&&T.setClearColor(0xffffff,.5),T.clear(),be&&St.render(n);let u=T.toneMapping;T.toneMapping=0;let d=r.viewport;if(r.viewport!==void 0&&(r.viewport=void 0),x.setupLightsView(r),pe===!0&&bt.setGlobalState(T.clippingPlanes,r),_n(e,n,r),V.updateMultisampleRenderTarget(a),V.updateRenderTargetMipmap(a),Ee.has(`WEBGL_multisampled_render_to_texture`)===!1){let e=!1;for(let i=0,a=t.length;i<a;i++){let{object:a,geometry:o,material:s,group:c}=t[i];if(s.side===2&&a.layers.test(r.layers)){let t=s.side;s.side=1,s.needsUpdate=!0,vn(a,n,r,o,s,c),s.side=t,s.needsUpdate=!0,e=!0}}e===!0&&(V.updateMultisampleRenderTarget(a),V.updateRenderTargetMipmap(a))}T.setRenderTarget(s,c,l),T.setClearColor(re,ie),d!==void 0&&(r.viewport=d),T.toneMapping=u}function _n(e,t,n){let r=t.isScene===!0?t.overrideMaterial:null;for(let i=0,a=e.length;i<a;i++){let a=e[i],{object:o,geometry:s,group:c}=a,l=a.material;l.allowOverride===!0&&r!==null&&(l=r),o.layers.test(n.layers)&&vn(o,t,n,s,l,c)}}function vn(e,t,n,r,i,a){D!==null&&i.isNodeMaterial&&D.setObject(e,i),e.onBeforeRender(T,t,n,r,i,a),e.modelViewMatrix.multiplyMatrices(n.matrixWorldInverse,e.matrixWorld),e.normalMatrix.getNormalMatrix(e.modelViewMatrix),i.onBeforeRender(T,t,n,r,e,a),i.transparent===!0&&i.side===2&&i.forceSinglePass===!1?(i.side=1,i.needsUpdate=!0,T.renderBufferDirect(n,t,r,i,e,a),i.side=0,i.needsUpdate=!0,T.renderBufferDirect(n,t,r,i,e,a),i.side=2):T.renderBufferDirect(n,t,r,i,e,a),e.onAfterRender(T,t,n,r,i,a)}function yn(e){let t=0;for(let n of e)n.texture!==null&&t++;return t}function bn(e,t,n){t.isScene!==!0&&(t=ye);let r=B.get(e),i=x.state.lights,a=x.state.shadowsArray,o=i.state.version,s=ft.getParameters(e,i.state,a,t,n,x.state.lightProbeGridArray),c=ft.getProgramCacheKey(s),l=r.programs;r.environment=e.isMeshStandardMaterial||e.isMeshLambertMaterial||e.isMeshPhongMaterial?t.environment:null,r.fog=t.fog;let u=e.isMeshStandardMaterial||e.isMeshLambertMaterial&&!e.envMap||e.isMeshPhongMaterial&&!e.envMap;r.envMap=ct.get(e.envMap||r.environment,u),r.envMapRotation=r.environment!==null&&e.envMap===null?t.environmentRotation:e.envMapRotation,l===void 0&&(e.addEventListener(`dispose`,cn),l=new Map,r.programs=l,r.programVariants=new Map);let d=l.get(c);if(d!==void 0){if(r.currentProgram===d&&r.lightsStateVersion===o)return Sn(e,s),d}else s.uniforms=ft.getUniforms(e),D!==null&&e.isNodeMaterial&&D.build(e,n,s),e.onBeforeCompile(s,T),d=ft.acquireProgram(s,c),l.set(c,d),r.uniforms=s.uniforms;let f=r.uniforms;return(!e.isShaderMaterial&&!e.isRawShaderMaterial||e.clipping===!0)&&(f.clippingPlanes=bt.uniform),Sn(e,s),r.needsLights=e.isMeshLambertMaterial||e.isMeshToonMaterial||e.isMeshPhongMaterial||e.isMeshStandardMaterial||e.isShadowMaterial||e.isShaderMaterial&&e.lights===!0,r.lightsStateVersion=o,r.needsLights&&(f.ambientLightColor.value=i.state.ambient,f.sunLights.value=i.state.sun,f.sunLightShadows.value=i.state.sunShadow,f.directionalLights.value=i.state.directional,f.directionalLightShadows.value=i.state.directionalShadow,f.spotLights.value=i.state.spot,f.spotLightShadows.value=i.state.spotShadow,f.rectAreaLights.value=i.state.rectArea,f.ltc_1.value=i.state.rectAreaLTC1,f.ltc_2.value=i.state.rectAreaLTC2,f.pointLights.value=i.state.point,f.pointLightShadows.value=i.state.pointShadow,f.hemisphereLights.value=i.state.hemi,f.sunShadowMatrix.value=i.state.sunShadowMatrix,f.sunShadowCascade.value=i.state.sunShadowCascade,f.directionalShadowMatrix.value=i.state.directionalShadowMatrix,f.spotLightMatrix.value=i.state.spotLightMatrix,f.spotLightMap.value=i.state.spotLightMap,f.pointShadowMatrix.value=i.state.pointShadowMatrix),r.numLightProbeGrids=yn(x.state.lightProbeGridArray),r.currentProgram=d,r.uniformsList=null,d}function xn(e){if(e.uniformsList===null){let t=e.currentProgram.getUniforms();e.uniformsList=xh.seqWithValue(t.seq,e.uniforms)}return e.uniformsList}function Sn(e,t){let n=B.get(e);n.outputColorSpace=t.outputColorSpace,n.batching=t.batching,n.batchingColor=t.batchingColor,n.instancing=t.instancing,n.instancingColor=t.instancingColor,n.instancingMorph=t.instancingMorph,n.skinning=t.skinning,n.morphTargets=t.morphTargets,n.morphNormals=t.morphNormals,n.morphColors=t.morphColors,n.morphTargetsCount=t.morphTargetsCount,n.numClippingPlanes=t.numClippingPlanes,n.numIntersection=t.numClipIntersection,n.vertexAlphas=t.vertexAlphas,n.vertexTangents=t.vertexTangents,n.toneMapping=t.toneMapping}function Cn(e){let t=B.get(e);return(t.__readFormat!==e.format||t.__readType!==e.type)&&(t.__readFormat=e.format,t.__readType=e.type,t.__formatReadable=et.textureFormatReadable(e.format),t.__typeReadable=et.textureTypeReadable(e.type)),t}pn.setAnimationLoop(function(e){un&&un(e)}),typeof self<`u`&&pn.setContext(self),this.setAnimationLoop=function(e){un=e,rn.setAnimationLoop(e),e===null?pn.stop():pn.start()},rn.addEventListener(`sessionstart`,dn),rn.addEventListener(`sessionend`,fn),this.render=function(e,t){if(t!==void 0&&t.isCamera!==!0){U(`WebGLRenderer.render: camera is not an instance of THREE.Camera.`);return}if(E===!0)return;D!==null&&D.renderStart(e,t);let n=rn.enabled===!0&&rn.isPresenting===!0,r=w!==null&&(N===null||n)&&w.begin(T,N);if(e.matrixWorldAutoUpdate===!0&&e.updateMatrixWorld(),t.parent===null&&t.matrixWorldAutoUpdate===!0&&t.updateMatrixWorld(),rn.enabled===!0&&rn.isPresenting===!0&&(w===null||w.isCompositing()===!1)&&(rn.cameraAutoUpdate===!0&&rn.updateCamera(t),t=rn.getCamera()),e.isScene===!0&&e.onBeforeRender(T,e,t,N),x=yt.get(e,C.length),x.init(t),x.state.textureUnits=V.getTextureUnits(),C.push(x),he.multiplyMatrices(t.projectionMatrix,t.matrixWorldInverse),t.isArrayCamera?fe.setFromArrayCamera(t):de.setFromProjectionMatrix(he,_r,t.reversedDepth),me=this.localClippingEnabled,pe=bt.init(this.clippingPlanes,me),b=vt.get(e,S.length),b.init(),S.push(b),this.info.render.frame++,rn.enabled===!0&&rn.isPresenting===!0){let e=T.xr.getDepthSensingMesh();e!==null&&mn(e,t,-1/0,T.sortObjects)}mn(e,t,0,T.sortObjects),b.finish(),D!==null&&D.updateLights(x.state.lightsArray),T.sortObjects===!0&&b.sort(oe,se),(be=rn.enabled===!1||rn.isPresenting===!1||rn.hasDepthSensing()===!1)&&St.addToRenderList(b,e),this.info.autoReset===!0&&this.info.reset(),pe===!0&&bt.beginShadows();let i=x.state.shadowsArray;if(xt.render(i,e,t),pe===!0&&bt.endShadows(),(r&&w.hasRenderPass())===!1){let n=b.opaque,r=b.transmissive;if(x.setupLights(),t.isArrayCamera){let i=t.cameras;if(r.length>0)for(let t=0,a=i.length;t<a;t++)gn(n,r,e,i[t]);be&&St.render(e);for(let t=0,n=i.length;t<n;t++){let n=i[t];hn(b,e,n,n.viewport)}}else r.length>0&&gn(n,r,e,t),be&&St.render(e),hn(b,e,t)}N!==null&&M===0&&(V.updateMultisampleRenderTarget(N),V.updateRenderTargetMipmap(N)),r&&w.end(T),e.isScene===!0&&e.onAfterRender(T,e,t),en.resetDefaultState(),ee=-1,P=null,C.pop(),C.length>0?(x=C[C.length-1],V.setTextureUnits(x.state.textureUnits),pe===!0&&bt.setGlobalState(T.clippingPlanes,x.state.camera)):x=null,S.pop(),b=S.length>0?S[S.length-1]:null,D!==null&&D.renderEnd()},this.getActiveCubeFace=function(){return j},this.getActiveMipmapLevel=function(){return M},this.getRenderTarget=function(){return N},this.setRenderTargetTextures=function(e,t,n){let r=B.get(e);r.__autoAllocateDepthBuffer=e.resolveDepthBuffer===!1,r.__autoAllocateDepthBuffer===!1&&(r.__useRenderToTexture=!1),B.get(e.texture).__webglTexture=t,B.get(e.depthTexture).__webglTexture=r.__autoAllocateDepthBuffer?void 0:n,r.__hasExternalTextures=!0},this.setRenderTargetFramebuffer=function(e,t){let n=B.get(e);n.__webglFramebuffer=t,n.__useDefaultFramebuffer=t===void 0},this.setRenderTarget=function(e,t=0,n=0){N=e,j=t,M=n;let r=null,i=!1,a=!1;if(e){let o=B.get(e);if(o.__useDefaultFramebuffer!==void 0){z.bindFramebuffer(R.FRAMEBUFFER,o.__webglFramebuffer),te.copy(e.viewport),F.copy(e.scissor),ne=e.scissorTest,z.viewport(te),z.scissor(F),z.setScissorTest(ne),ee=-1;return}if(o.__webglFramebuffer===void 0)V.setupRenderTarget(e);else if(o.__hasExternalTextures)V.rebindTextures(e,B.get(e.texture).__webglTexture,B.get(e.depthTexture).__webglTexture);else if(e.depthBuffer){let t=e.depthTexture;if(o.__boundDepthTexture!==t){if(t!==null&&B.has(t)&&(e.width!==t.image.width||e.height!==t.image.height))throw Error(`THREE.WebGLRenderer: Attached DepthTexture is initialized to the incorrect size.`);V.setupDepthRenderbuffer(e)}}let s=e.texture;(s.isData3DTexture||s.isDataArrayTexture||s.isCompressedArrayTexture)&&(a=!0);let c=B.get(e).__webglFramebuffer;e.isWebGLCubeRenderTarget?(r=Array.isArray(c[t])?c[t][n]:c[t],i=!0):r=e.samples>0&&V.useMultisampledRTT(e)===!1?B.get(e).__webglMultisampledFramebuffer:Array.isArray(c)?c[n]:c,te.copy(e.viewport),F.copy(e.scissor),ne=e.scissorTest}else te.copy(ce).multiplyScalar(ae).round(),F.copy(le).multiplyScalar(ae).round(),ne=ue;if(n!==0&&(r=O),z.bindFramebuffer(R.FRAMEBUFFER,r)&&z.drawBuffers(e,r),z.viewport(te),z.scissor(F),z.setScissorTest(ne),i){let r=B.get(e.texture);R.framebufferTexture2D(R.FRAMEBUFFER,R.COLOR_ATTACHMENT0,R.TEXTURE_CUBE_MAP_POSITIVE_X+t,r.__webglTexture,n)}else if(a)for(let r=0;r<e.textures.length;r++){let i=B.get(e.textures[r]);R.framebufferTextureLayer(R.FRAMEBUFFER,R.COLOR_ATTACHMENT0+r,i.__webglTexture,n,t)}else if(e!==null&&n!==0){let t=B.get(e.texture);R.framebufferTexture2D(R.FRAMEBUFFER,R.COLOR_ATTACHMENT0,R.TEXTURE_2D,t.__webglTexture,n)}ee=-1},this.readRenderTargetPixels=function(e,t,n,r,i,a,o,s=0){if(!(e&&e.isWebGLRenderTarget)){U(`WebGLRenderer.readRenderTargetPixels: renderTarget is not THREE.WebGLRenderTarget.`);return}let c=B.get(e).__webglFramebuffer;if(e.isWebGLCubeRenderTarget&&o!==void 0&&(c=c[o]),Array.isArray(c)&&(c=c[0]),c){let o=z.getBoundFramebuffer(R.READ_FRAMEBUFFER);z.bindFramebuffer(R.READ_FRAMEBUFFER,c);try{let o=e.textures[s],c=o.format,l=o.type;e.textures.length>1&&R.readBuffer(R.COLOR_ATTACHMENT0+s);let u=Cn(o);if(u.__formatReadable===!1){U(`WebGLRenderer.readRenderTargetPixels: renderTarget is not in RGBA or implementation defined format.`);return}if(u.__typeReadable===!1){U(`WebGLRenderer.readRenderTargetPixels: renderTarget is not in UnsignedByteType or implementation defined type.`);return}t>=0&&t<=e.width-r&&n>=0&&n<=e.height-i&&R.readPixels(t,n,r,i,Et.convert(c),Et.convert(l),a)}finally{z.bindFramebuffer(R.READ_FRAMEBUFFER,o)}}},this.readRenderTargetPixelsAsync=async function(e,t,n,r,i,a,o,s=0){if(!(e&&e.isWebGLRenderTarget))throw Error(`THREE.WebGLRenderer.readRenderTargetPixels: renderTarget is not THREE.WebGLRenderTarget.`);let c=B.get(e).__webglFramebuffer;if(e.isWebGLCubeRenderTarget&&o!==void 0&&(c=c[o]),Array.isArray(c)&&(c=c[0]),c){if(t>=0&&t<=e.width-r&&n>=0&&n<=e.height-i){let o=z.getBoundFramebuffer(R.READ_FRAMEBUFFER);z.bindFramebuffer(R.READ_FRAMEBUFFER,c);let l=e.textures[s],u=l.format,d=l.type;e.textures.length>1&&R.readBuffer(R.COLOR_ATTACHMENT0+s);let f=Cn(l);if(f.__formatReadable===!1)throw Error(`THREE.WebGLRenderer.readRenderTargetPixelsAsync: renderTarget is not in RGBA or implementation defined format.`);if(f.__typeReadable===!1)throw Error(`THREE.WebGLRenderer.readRenderTargetPixelsAsync: renderTarget is not in UnsignedByteType or implementation defined type.`);let p=R.createBuffer();R.bindBuffer(R.PIXEL_PACK_BUFFER,p),R.bufferData(R.PIXEL_PACK_BUFFER,a.byteLength,R.STREAM_READ),R.readPixels(t,n,r,i,Et.convert(u),Et.convert(d),0),R.bindBuffer(R.PIXEL_PACK_BUFFER,null),z.bindFramebuffer(R.READ_FRAMEBUFFER,o);let m=R.fenceSync(R.SYNC_GPU_COMMANDS_COMPLETE,0);return R.flush(),await function(e,t,n){return new Promise(function(r,i){function a(){switch(e.clientWaitSync(t,e.SYNC_FLUSH_COMMANDS_BIT,0)){case e.WAIT_FAILED:i();break;case e.TIMEOUT_EXPIRED:setTimeout(a,n);break;default:r()}}setTimeout(a,n)})}(R,m,4),R.bindBuffer(R.PIXEL_PACK_BUFFER,p),R.getBufferSubData(R.PIXEL_PACK_BUFFER,0,a),R.bindBuffer(R.PIXEL_PACK_BUFFER,null),R.deleteBuffer(p),R.deleteSync(m),a}throw Error(`THREE.WebGLRenderer.readRenderTargetPixelsAsync: requested read bounds are out of range.`)}},this.copyFramebufferToTexture=function(e,t=null,n=0){let r=2**-n,i=Math.floor(e.image.width*r),a=Math.floor(e.image.height*r),o=t===null?0:t.x,s=t===null?0:t.y;V.setTexture2D(e,0),z.activeTexture(R.TEXTURE0),R.copyTexSubImage2D(R.TEXTURE_2D,n,0,0,o,s,i,a),z.unbindTexture()},this.copyTextureToTexture=function(e,t,n=null,r=null,i=0,a=0){let o,s,c,l,u,d,f,p,m,h=e.isCompressedTexture?e.mipmaps[a]:e.image;if(n!==null)o=n.max.x-n.min.x,s=n.max.y-n.min.y,c=n.isBox3?n.max.z-n.min.z:1,l=n.min.x,u=n.min.y,d=n.isBox3?n.min.z:0;else{let t=2**-i;o=Math.floor(e.width*t),s=Math.floor(e.height*t),c=e.isDataArrayTexture?h.depth:e.isData3DTexture?Math.floor(h.depth*t):1,d=u=l=0}r===null?m=p=f=0:(f=r.x,p=r.y,m=r.z);let g=Et.convert(t.format),_=Et.convert(t.type),v;t.isData3DTexture?(V.setTexture3D(t,0),v=R.TEXTURE_3D):t.isDataArrayTexture||t.isCompressedArrayTexture?(V.setTexture2DArray(t,0),v=R.TEXTURE_2D_ARRAY):(V.setTexture2D(t,0),v=R.TEXTURE_2D),z.activeTexture(R.TEXTURE0),z.pixelStorei(R.UNPACK_FLIP_Y_WEBGL,t.flipY),z.pixelStorei(R.UNPACK_PREMULTIPLY_ALPHA_WEBGL,t.premultiplyAlpha),z.pixelStorei(R.UNPACK_ALIGNMENT,t.unpackAlignment);let y=z.getParameter(R.UNPACK_ROW_LENGTH),b=z.getParameter(R.UNPACK_IMAGE_HEIGHT),x=z.getParameter(R.UNPACK_SKIP_PIXELS),S=z.getParameter(R.UNPACK_SKIP_ROWS),C=z.getParameter(R.UNPACK_SKIP_IMAGES);z.pixelStorei(R.UNPACK_ROW_LENGTH,h.width),z.pixelStorei(R.UNPACK_IMAGE_HEIGHT,h.height),z.pixelStorei(R.UNPACK_SKIP_PIXELS,l),z.pixelStorei(R.UNPACK_SKIP_ROWS,u),z.pixelStorei(R.UNPACK_SKIP_IMAGES,d);let w=e.isDataArrayTexture||e.isData3DTexture,T=t.isDataArrayTexture||t.isData3DTexture;if(e.isDepthTexture){let n=B.get(e),r=B.get(t),h=B.get(n.__renderTarget),g=B.get(r.__renderTarget);z.bindFramebuffer(R.READ_FRAMEBUFFER,h.__webglFramebuffer),z.bindFramebuffer(R.DRAW_FRAMEBUFFER,g.__webglFramebuffer);for(let n=0;n<c;n++)w&&(R.framebufferTextureLayer(R.READ_FRAMEBUFFER,R.COLOR_ATTACHMENT0,B.get(e).__webglTexture,i,d+n),R.framebufferTextureLayer(R.DRAW_FRAMEBUFFER,R.COLOR_ATTACHMENT0,B.get(t).__webglTexture,a,m+n)),R.blitFramebuffer(l,u,l+o,u+s,f,p,f+o,p+s,R.DEPTH_BUFFER_BIT,R.NEAREST);z.bindFramebuffer(R.READ_FRAMEBUFFER,null),z.bindFramebuffer(R.DRAW_FRAMEBUFFER,null)}else if(i!==0||e.isRenderTargetTexture||B.has(e)){let n=B.get(e),r=B.get(t);z.bindFramebuffer(R.READ_FRAMEBUFFER,k),z.bindFramebuffer(R.DRAW_FRAMEBUFFER,A);for(let e=0;e<c;e++)w?R.framebufferTextureLayer(R.READ_FRAMEBUFFER,R.COLOR_ATTACHMENT0,n.__webglTexture,i,d+e):R.framebufferTexture2D(R.READ_FRAMEBUFFER,R.COLOR_ATTACHMENT0,R.TEXTURE_2D,n.__webglTexture,i),T?R.framebufferTextureLayer(R.DRAW_FRAMEBUFFER,R.COLOR_ATTACHMENT0,r.__webglTexture,a,m+e):R.framebufferTexture2D(R.DRAW_FRAMEBUFFER,R.COLOR_ATTACHMENT0,R.TEXTURE_2D,r.__webglTexture,a),i===0?T?R.copyTexSubImage3D(v,a,f,p,m+e,l,u,o,s):R.copyTexSubImage2D(v,a,f,p,l,u,o,s):R.blitFramebuffer(l,u,l+o,u+s,f,p,f+o,p+s,R.COLOR_BUFFER_BIT,R.NEAREST);z.bindFramebuffer(R.READ_FRAMEBUFFER,null),z.bindFramebuffer(R.DRAW_FRAMEBUFFER,null)}else T?e.isDataTexture||e.isData3DTexture?R.texSubImage3D(v,a,f,p,m,o,s,c,g,_,h.data):t.isCompressedArrayTexture?R.compressedTexSubImage3D(v,a,f,p,m,h.width,h.height,c,g,h.data):R.texSubImage3D(v,a,f,p,m,o,s,c,g,_,h):e.isDataTexture?R.texSubImage2D(R.TEXTURE_2D,a,f,p,o,s,g,_,h.data):e.isCompressedTexture?R.compressedTexSubImage2D(R.TEXTURE_2D,a,f,p,h.width,h.height,g,h.data):R.texSubImage2D(R.TEXTURE_2D,a,f,p,o,s,g,_,h);z.pixelStorei(R.UNPACK_ROW_LENGTH,y),z.pixelStorei(R.UNPACK_IMAGE_HEIGHT,b),z.pixelStorei(R.UNPACK_SKIP_PIXELS,x),z.pixelStorei(R.UNPACK_SKIP_ROWS,S),z.pixelStorei(R.UNPACK_SKIP_IMAGES,C),a===0&&t.generateMipmaps===!0&&t.mipmapsAutoUpdate===!0&&R.generateMipmap(v),z.unbindTexture()},this.initRenderTarget=function(e){B.get(e).__webglFramebuffer===void 0&&V.setupRenderTarget(e)},this.initTexture=function(e){e.isCubeTexture?V.setTextureCube(e,0):e.isData3DTexture?V.setTexture3D(e,0):e.isDataArrayTexture||e.isCompressedArrayTexture?V.setTexture2DArray(e,0):V.setTexture2D(e,0),z.unbindTexture()},this.resetState=function(){j=0,M=0,N=null,z.reset(),en.reset()},typeof __THREE_DEVTOOLS__<`u`&&__THREE_DEVTOOLS__.dispatchEvent(new CustomEvent(`observe`,{detail:this}))}get coordinateSystem(){return _r}get outputColorSpace(){return this._outputColorSpace}set outputColorSpace(e){this._outputColorSpace=e;let t=this.getContext();t.drawingBufferColorSpace=J._getDrawingBufferColorSpace(e),t.unpackColorSpace=J._getUnpackColorSpace()}},E_=class{#e;#t=null;#n=null;#r=!1;constructor(e){this.#e=e,this.again()}again(){this.#t=this.#e.getExtension(`EXT_disjoint_timer_query_webgl2`),this.#n=null,this.#r=!1}begin(){this.#t!==null&&this.#n===null&&(this.#n=this.#e.createQuery(),this.#e.beginQuery(this.#t.TIME_ELAPSED_EXT,this.#n),this.#r=!0)}end(){this.#r&&(this.#r=!1,this.#e.endQuery(this.#t.TIME_ELAPSED_EXT))}read(){let[e,t]=[this.#e,this.#n];if(this.#t===null||t===null||this.#r||e.getQueryParameter(t,e.QUERY_RESULT_AVAILABLE)!==!0)return null;let n=e.getQueryParameter(t,e.QUERY_RESULT),r=e.getParameter(this.#t.GPU_DISJOINT_EXT);return e.deleteQuery(t),this.#n=null,r?null:n/1e6}},e1=new Float32Array([-1,-1,1,-1,1,1,-1,1]),t1=new Uint16Array([0,1,2,0,2,3]),n1=class{geometry=new pd;#e;#t=[];constructor(e,t){if(this.#e=e,t!==void 0){let{mesh:e,moments:n}=t;for(let[t,n]of[[`corner`,3],[`normal`,3],[`inside`,4],[`look`,4],[`moves`,3]])this.geometry.setAttribute(t,new vs(e[t],n));if(this.geometry.setIndex(new vs(e.index,1)),n!==null){let{outs:e,glows:t,states:r}=n;this.#n(`out1`,e[0],4,!1),this.#n(`out2`,e[1],4,!1),this.#n(`glow1`,t[0],4,!0),this.#n(`glow2`,t[1],4,!0),this.#n(`state`,new Uint8Array(r.buffer),4,!0)}}else if(e.sizes===null)this.geometry.setAttribute(`corner`,new vs(e1,2)),this.geometry.setIndex(new vs(t1,1));else{let{corners:t,faces:n,index:r}=function(){let e=[[[-.5,1,-.5],[-.5,1,.5],[.5,1,.5],[.5,1,-.5]],[[-.5,0,.5],[.5,0,.5],[.5,1,.5],[-.5,1,.5]],[[.5,0,.5],[.5,0,-.5],[.5,1,-.5],[.5,1,.5]]];return{corners:new Float32Array(e.flat(2)),faces:new Float32Array(e.flatMap((e,t)=>[t,t,t,t])),index:new Uint16Array(e.flatMap((e,t)=>[0,1,2,0,2,3].map(e=>t*4+e)))}}();this.geometry.setAttribute(`corner`,new vs(t,3)),this.geometry.setAttribute(`face`,new vs(n,1)),this.geometry.setIndex(new vs(r,1)),this.#n(`size`,e.sizes,3,!1)}e.edges.length>0&&this.#n(`edge`,new Uint8Array(e.edges.buffer),4,!0),this.#n(`origin`,e.origins,4,!1),this.#n(`light`,new Uint8Array(e.lights.buffer),4,!0)}#n(e,t,n,r){let i=new ml(t,n,r);i.setUsage(hr),this.geometry.setAttribute(e,i),this.#t.push([i,n])}send(){let{count:e}=this.#e;this.geometry.instanceCount=e;let t=0;for(let[n,r]of this.#t)n.clearUpdateRanges(),e!==0&&(n.addUpdateRange(0,e*r),n.needsUpdate=!0,t+=e*r*n.array.BYTES_PER_ELEMENT);return t}},r1=[4,8,16,32,16,8],i1=class{work={calls:0,boxes:0,bytes:0,pixels:[]};#e;chip;#t=new sd;#n={camera:{value:new xi},top:{value:new K},front:{value:new K},side:{value:new K},ground:{value:new K},ink:{value:new K},acid:{value:new K},hairline:{value:1},glowPass:{value:0},floorLight:{value:null},lightMap:{value:new xi},middle:{value:new xi},selected:{value:new xi},options:{value:new K}};#r=new cc;#i;#a;#o;#s=[];#c=null;#l=[];#u=null;#d=new uo;#f=new uo;constructor(e){this.#e=new T_({canvas:e,antialias:!0,alpha:!1,powerPreference:`low-power`}),this.#e.autoClear=!1,this.#e.info.autoReset=!1,this.#e.setPixelRatio(1),this.#p(),this.chip=new E_(this.#e.getContext()),e.addEventListener(`webglcontextrestored`,()=>{this.#p(),this.chip.again()}),this.#r.setAttribute(`corner`,new vs(e1,2)),this.#r.setIndex(new vs(t1,1)),this.#i=[0,1,2].map(()=>this.#h(w,!1)),this.#a=[0,1].map(()=>this.#h(T,!1)),this.#o=this.#h(E,!0)}#p(){this.#e.setClearColor(0,0)}resize(e,t,n){let r=Math.max(1,Math.round(e*n)),i=Math.max(1,Math.round(t*n));this.#e.setSize(r,i,!1),this.#n.hairline.value=Math.max(1,n*.62);for(let e of this.#s)e.dispose();this.#s=r1.map((e,t)=>{let n={samples:t===0?4:0,depthBuffer:t===0,minFilter:Se,magFilter:Se};return new Ci(Math.max(1,Math.ceil(r/e)),Math.max(1,Math.ceil(i/e)),n)});let a=(e,t,n)=>{let r=this.#s[t];e.first.value=r.texture,e.second.value=n===void 0?null:this.#s[n].texture,e.pixel.value.set(1/r.width,1/r.height)};this.#i.forEach((e,t)=>{a(e,t)}),a(this.#a[0],3,2),a(this.#a[1],4,1),a(this.#o,5,0)}use(e,t){for(let{geometry:e}of this.#l)e.dispose();for(let e of[this.#d,this.#f])e.traverse(e=>{e instanceof dl&&e.material.dispose()});let n=e.copies.map(e=>new n1(e.batch,e)),r=new n1(e.standing),i=new n1(e.plates),a=new n1(e.boxes),o=new n1(e.beams),s=new n1(e.lamps);this.#l=[...n,r,i,a,o,s];let c=`#define depthRange ${((t.width+t.depth)*4).toFixed(1)}
`,l={...y,vertex:c+y.vertex},u=({mesh:{kinds:e,ways:t},moments:n})=>{let r=(n===null?``:`#define STATION
`)+c+b.vertex,i={...this.#n,kinds:{value:e},ways:{value:t}},a=this.#g({...b,vertex:r},i,!0,!1);return a.side=0,a},d=this.#g(l,this.#n,!0,!1),f=this.#g(l,this.#n,!0,!1);f.depthFunc=1,this.#u=a1(this.#r,this.#g(S,this.#n,!1,!1),0),this.#d=o1(this.#u,...n.map(({geometry:t},n)=>a1(t,u(e.copies[n]),1)),a1(r.geometry,d,1),a1(i.geometry,f,2),a1(a.geometry,d,3),a1(o.geometry,this.#g({...l,fragment:x.fragment},this.#n,!0,!0),4)),this.#f=o1(a1(s.geometry,this.#g(C,this.#n,!1,!0),0)),this.light(t)}light(e){this.#c?.dispose(),this.#c=new Ci(e.columns,e.rows,{depthBuffer:!1,minFilter:be,magFilter:be}),this.#n.floorLight.value=this.#c.texture,this.#n.lightMap.value.set(e.x,e.z,e.width,e.depth)}colours(e){for(let t of[`top`,`front`,`side`,`ground`,`ink`,`acid`])this.#n[t].value.set(...e[t])}draw(e){if(this.#c===null||this.#u===null)return;let t=this.#n;t.camera.value.set(...e.camera),t.middle.value.set(...e.middle),t.selected.value.set(...e.selected),t.options.value.set(...e.options);let{info:n}=this.#e;if(n.reset(),this.work.bytes=this.#l.reduce((e,t)=>e+t.send(),0),this.work.boxes=this.#l.reduce((e,t)=>e+t.geometry.instanceCount,0),this.work.pixels=[],this.chip.begin(),this.#m(this.#f,this.#c,!0),t.glowPass.value=0,this.#m(this.#d,null,!0),e.halo){let[e,...n]=this.#s;t.glowPass.value=1,this.#u.visible=!1,this.#m(this.#d,e,!0),this.#u.visible=!0,[...this.#i,...this.#a].forEach((e,t)=>{this.#m(e.scene,n[t],!1)}),this.#m(this.#o.scene,null,!1)}this.chip.end(),this.work.calls=n.render.calls}#m(e,t,n){this.#e.setRenderTarget(t),n&&this.#e.clear(),this.#e.render(e,this.#t);let{width:r,height:i}=t??this.#e.domElement;this.work.pixels.push(r*i)}#h(e,t){let n={first:{value:null},second:{value:null},pixel:{value:new G}};return{scene:o1(a1(this.#r,this.#g(e,n,!1,t),0)),...n}}#g(e,t,n,r){return new cu({glslVersion:gr,vertexShader:e.vertex,fragmentShader:e.fragment,uniforms:t,depthTest:n,depthWrite:n&&!r,side:2,transparent:!0,...r?{blending:5,blendEquation:100,blendSrc:201,blendDst:201,blendSrcAlpha:201,blendDstAlpha:201}:{blending:0}})}};function a1(e,t,n){let r=new dl(e,t);return r.frustumCulled=!1,r.renderOrder=n,r}function o1(...e){let t=new uo;return t.matrixWorldAutoUpdate=!1,t.add(...e),t}var s1=[`idle`,`busy`,`blocked`,`starved`,`unattended`,`unequipped`,`down`,`setup`,`stopped`,`off`,`waiting`,`held`],c1=[`busy`,`walking`,`free`,`missing`,`off`],l1=[`held`,`returning`,`free`],u1=[`unit`,`room`,`advance`,`lateStation`,`lineEmpty`,`lineChangeover`,`people`,`equipment`],d1=(e,t)=>e*2**21+t,f1=({from:e=0,end:t,complete:n})=>e>0&&n&&t<=e,p1=({from:e=0,horizon:t},n)=>(n-e)/(t-e||1),m1=({from:e=0,horizon:t},n)=>e+Math.max(0,Math.min(1,n))*(t-e),h1=(e,{from:t=0},n)=>n-t>600?e/(n-t)*3600:null;function g1(e,t){let n=0,r=e.length;for(;n<r;){let i=n+r>>1;e[i]<=t?n=i+1:r=i}return n-1}var _1=(e,t)=>Math.max(0,g1(e.at,t)),v1=({station:e},t)=>e===null?-1:e.stop[_1(e,t)],y1=()=>({idle:0,busy:0,blocked:0,starved:0,unattended:0,unequipped:0,down:0,setup:0,stopped:0,off:0,waiting:0,held:0}),b1=()=>({busy:0,walking:0,free:0,missing:0,off:0}),x1=()=>({held:0,returning:0,free:0});function S1(e,t,n){let r=y1(),i=t.station,a=n-e.begins;if(i===null||a<=0)return r;let o=function(e,t,n,r){for(let e of s1)r[e]=0;let i=n-t;if(i<=0)return r[e.state[_1(e,n)]]=1,r;let a=n;for(let o=_1(e,n);o>=0&&a>t;o--){let n=o===0?t:Math.max(t,e.at[o]);r[e.state[o]]+=(a-n)/i,a=n}return r}(i,e.from,n,y1());for(let i of s1)r[i]=(t.before[i]+o[i]*Math.max(0,n-e.from))/a;return r}function C1(e,t,n,r){let{start:i,work:a,done:o}=t.cycles,s=t.station;if(s===null)return 0;let c=Math.max(i[n],e.from),l=o[n],u=r;for(let e=_1(s,r);e>=0&&u>c;e--){let t=e===0?c:Math.max(c,s.at[e]);s.working[e]&&(l+=u-t),u=t}return a[n]>0?Math.min(1,l/a[n]):1}function w1(e,t){let{start:n,end:r}=e.cycles,i=-1;for(let e=g1(n,t),a=0;e>=0&&a<64;e--,a++)r[e]>t&&(i=e);return i}function T1(e,t,n){let{arrived:r,left:i,leftMax:a}=e.visits,o=g1(r,t);for(let e=g1(a,t)+1;e<=o;e++)i[e]>t&&n(e)}function E1(e,t){let n=0;return T1(e,t,()=>n++),n}var e0=(e,t)=>e.deliveredBefore+g1(e.visits.arrived,t)+1;function t0(e,t){let{arrived:n,left:r,end:i}=e.visits,a=e.scrappedBefore;for(let e=g1(n,t);e>=0;e--)i[e]===`scrapped`&&r[e]<=t&&a++;return a}var n0=(e,t)=>e.people.flatMap(({at:e,state:n,station:r,task:i})=>{let a=g1(e,t);return a<0?[]:[{state:n[a],station:r[a],task:i[a],since:e[a]}]});function r0(e,t){let n=b1();for(let{state:r}of n0(e,t))n[r]++;return n}var i0=(e,{people:t,before:n},r)=>o0(e,t,n,c1,r),a0=(e,{pieces:t,before:n},r)=>o0(e,t,n,l1,r);function o0(e,t,n,r,i){let a=Object.fromEntries(r.map(e=>[e,0])),o=i-e.begins;if(o<=0||t.length===0)return a;for(let{at:n,state:r}of t)for(let t=g1(n,i),o=i;t>=0&&o>e.from;t--){let i=Math.max(e.from,n[t]);a[r[t]]+=o-i,o=i}for(let e of r)a[e]=(a[e]+n[e])/(o*t.length);return a}var s0=(e,t)=>e.pieces.flatMap(({at:e,state:n,unit:r})=>{let i=g1(e,t);return i<0?[]:[{state:n[i],unit:r[i],since:e[i]}]});function c0(e,t){let n=x1();for(let{state:r}of s0(e,t))n[r]++;return n}function l0(e,t,n){let r=new Map;if(t.size===0)return r;for(let[i,a]of e.components.entries())if(T1(a,n,e=>{let n=a.visits.unit[e];t.has(n)&&r.set(n,i)}),r.size===t.size)break;return r}var u0=1e-7,d0=e=>e.station??e.line??e.calendar;function f0(e,t,n){return e[n>0?g1(e,t+u0)+1:g1(e,t-u0)]??n*(1/0)}function p0(e,t,n,r){let i=n*(1/0),a=e=>{Number.isFinite(e)&&(i=n>0?Math.min(i,e):Math.max(i,e))},o=e=>{let r=d0(e);r!==null&&a(f0(r.at,t,n)),a(f0(e.visits.arrived,t,n)),a(f0(e.advances,t,n));for(let{at:r}of e.crew?.people??[])a(f0(r,t,n));for(let{at:r}of e.gear?.pieces??[])a(f0(r,t,n));for(let r of e.visits.left)(n>0?r>t+u0:r<t-u0)&&a(r)},s=e.components[r];return s===void 0?e.components.forEach(o):o(s),i}function*m0(e,t,n,r){let i=t;for(;;){let a=e.peek(i);if(a===null)return null;let o=p0(a,t,n,r);if(n>0?Number.isFinite(o):o>=a.from)return o;if(n>0?a.till>=e.end:a.from<=0)return null;i=n>0?Math.min(e.end,a.till+u0):a.from-u0,yield}}var h0=e=>e!==void 0&&![`Source`,`Sink`,`Buffer`,`Operator`,`Equipment`].includes(e.type),g0=[`busy`,`running`,`working`];function _0({station:e,waits:t},n,r,i,a){if(e===null)return[];let o=[],s=g1(t.at,n),c=t.wait[s]?.reason;for(s++;s<t.at.length&&t.at[s]<r&&t.at[s]<=i;s++){let e=t.wait[s]?.reason;e!==void 0&&e!==c&&(c!==void 0&&t.at[s]<(t.at[s+1]??1/0)&&o.unshift({time:t.at[s],state:a}),c=e)}return o}function v0(e,t,n,r=0){let i=[],a=d0(e);if(a===null)return i;for(let r=g1(a.at,t);r>=0&&i.length<n;r--){let n=a.state[r],o=n===a.state[r-1]&&a.stop[r]===a.stop[r-1];g0.includes(n)||o||a.at[r+1]===a.at[r]||(i.push(..._0(e,a.at[r],a.at[r+1]??1/0,t,n)),i.push({time:a.since[r],state:n}))}return i.filter(e=>e.time>=r).slice(0,n)}var y0={ms:.001,s:1,min:60,h:3600,d:86400},b0=(e,t)=>e===void 0?t:Number.parseFloat(e);function x0(e){let t=/^([\d.eE+-]+?)\s*(ms|min|s|h|d)$/.exec(e.trim()),n=t?.[2];return t===null||n===void 0?NaN:Number(t[1])*y0[n]}function S0(e){let[,t,n,r,i,a,o]=/^(.{10}).(.{8})(\.\d+)?(?:[Zz]|([+-])(\d\d):(\d\d))$/.exec(e),s=i===void 0?0:(i===`-`?-60:60)*(Number(a)*60+Number(o));return{utc:Date.parse(`${t}T${n}Z`)/1e3+Number(r??0)-s,offset:s}}var C0=1e-7;function w0(e,t){let n=e.findLast(({from:e})=>e<=t+C0)??e[0];return n===void 0?null:n.zero+t+C0}var T0=e=>typeof e==`string`?[e]:e;function*E0(e){for(let t of e.flow??[]){if(Array.isArray(t)){for(let e=1;e<t.length;e++)yield[t[e-1],t[e]];continue}let e=t;for(let t of T0(e.from))for(let n of T0(e.to??Object.keys(e.split??{})))yield[t,n]}}var ev=(e,t)=>t.type!==`Source`&&(e.parts[t.line]?.takt??0)>0,tv=e=>String(e).padStart(2,`0`);function nv(e){let t=Math.max(0,Math.floor(e)),n=Math.floor(t/86400),r=`${tv(Math.floor(t/3600)%24)}:${tv(Math.floor(t/60)%60)}:${tv(t%60)}`;return n>0?`${String(n)}d ${r}`:r}function rv(e){let t=new Date(Math.floor(e)*1e3);return{weekday:t.getUTCDay(),day:t.getUTCDate(),month:t.getUTCMonth(),year:t.getUTCFullYear()}}function iv(e,t,n=!1){let r=rv(e);return t.date(r.weekday,r.day,r.month,n?r.year:null)}var av=e=>nv((e%86400+86400)%86400);function ov(e,t,n,r=!0){let i=w0(t,e);return i===null?nv(e):`${iv(i,n,r)}, ${av(i)}`}function sv(e){let t=Math.max(0,Math.round(e));if(t<60)return`${String(t)}\xA0s`;let n=Math.floor(t/60);if(n<10)return`${String(n)}\xA0min ${String(t%60)}\xA0s`;if(n<60)return`${String(n)}\xA0min`;let r=Math.floor(n/60),i=(e,t)=>e===0?``:` ${String(e)}\xA0${t}`;return r<48?`${String(r)}\xA0h${i(n%60,`min`)}`:`${String(Math.floor(r/24))}\xA0d${i(r%24,`h`)}`}var cv=[1,5,10,30,60,300,600,900,1800,3600,7200,14400,21600,43200,86400,172800,604800],lv=1+1e-9,uv=e=>e.replace(/:\d\d$/,``);function dv(e,t,n,r){let i=[],a=t%604800==0?345600:Math.ceil(n[0].zero/86400)*86400;return n.forEach(({from:o,zero:s},c)=>{let l=n[c+1]?.from??1/0;for(let n=Math.ceil((s+o-a)/t)*t+a;;n+=t){let a=n-s;if(a>=l||a>e*lv)return;a-(i.at(-1)?.time??-1/0)<t*.6||i.push({time:a,text:n%86400==0?iv(n,r):uv(av(n))})}}),i}var fv=e=>`${e>0&&e<.005?`<1`:String(Math.round(e*100))} %`;function pv(e,t){if(typeof e!=`object`||!e)return String(e);let n=e,r=e=>String(n[e]),i=n.per_variant??n.time;if(i!==void 0){let e=pv(i,t);return n.by===void 0?e:`${e}, ${t.by(hv(n.by,t))}`}if(n.share!==void 0&&n.shifts!==void 0)return`${r(`share`)}, ${t.inARow(r(`shifts`))}`;switch(n.dist){case`triangular`:return t.rangeMostly(r(`min`),r(`max`),r(`mode`));case`uniform`:return t.range(r(`min`),r(`max`));case`normal`:return`${r(`mean`)} ± ${r(`sd`)}`;case`weibull`:return t.weibull(r(`scale`),r(`shape`));case void 0:return`…`;default:return`mean`in n?t.average(r(`mean`)):r(`dist`)}}function mv(e,t,n=[]){let r=e;return Object.entries(t.parameters).flatMap(([e,i])=>{if(n.includes(e))return[];let a=r[e],o=Object.entries(r[`${e}_by_variant`]??{}).map(([e,n])=>[t.variant(e),pv(n,t),`part`]);return a===void 0?o.length===0?[]:[[i,t.perVariant],...o]:[[i,e.endsWith(`_by`)?hv(a,t):pv(a,t)],...o]})}function hv(e,t){return typeof e==`string`?e:`of`in e?t.byNumber(e.people,hv(e.of,t)):e.join(t.or)}var[gv,_v,vv]=[1e9,6e10,36e11],yv=3600,bv=12;function xv(e){let[t=``,n=``]=e.toExponential(1).split(`e`),r=+(Number(t)<2)-Number(n);return Math.max(-12,Math.min(bv,r))}function Sv(e,t,n){let r=e.number(Cv(t,n),Math.max(0,n));return/^-[0.,]*$/.test(r)?r.slice(1):r}function Cv(e,t){let n=Math.abs(e),r=10**Math.abs(t);if(t<0)return Math.sign(e)*Math.round(n/r)*r;if(n*2**(t+1)%2!=1)return Number(e.toFixed(t));let i=Math.floor(n*r);return Math.sign(e)*(i+i%2)/r}function wv(e,t,n){if(n===null)return function(e,t){let n=Math.abs(t);return n===0?`0`:Sv(e,t,n>=100?0:n>=1?1:Math.max(0,xv(n))).replace(/[.,]0$/,``)}(e,t);let r=xv(n);return`${Sv(e,t,r)} ± ${Sv(e,n,r)}`}function Tv(e,t,n){let r=(t,n,r=0)=>`${e.number(t,r)}\xA0${n}`,[i,a,o]=[Math.floor(t/vv),Math.floor(t%vv/_v),t%_v];return[...i>0?[r(i,`h`)]:[],...a>0||i>0&&o>0?[r(a,`min`)]:[],...o>0||t<_v?[r(o/gv,`s`,n)]:[]].join(` `)}var Ev=e=>e>0&&e<1?`<1`:e>99&&e<100?`>99`:String(Cv(e,0)),ey=e=>e.replace(/ ± .*?(\u00a0%)?$/,`$1`);function ty(e,t,n){let r=t.endsWith(`/s`)?yv:t===`share`?100:1,i=n*r;return ey(ny(e,t,n,5/10**([0,1,2].find(e=>Math.abs(i-Number(i.toFixed(e)))<1e-9)??3)/r))}function ny(e,t,n,r){if(t.endsWith(`/s`))return wv(e,n*yv,r===null?null:r*yv);if(t!==`s`&&t!==`share`)return wv(e,n,r);let i=Math.abs(n),a=r===null?Ev(i*100):wv(e,i*100,r*100),o=t===`s`?function(e,t,n){let r=Math.round(t*gv),i=Math.round((n??0)*gv),a=(e,t)=>Math.round(e/t)*t;if(i===0){if(r===0)return`0\xA0s`;if(r>=vv)return Tv(e,a(r,_v),0);let t=r>=10*gv?0:r>=gv?1:11-String(r).length;return Tv(e,a(r,10**(9-Math.min(t,9))),Math.min(t,9))}let o=Math.max(-9,Math.min(9,xv(i/gv))),s=10**(9-o),c=t=>{let n=a(t,s);return Tv(e,n>=vv&&s>=_v?a(n,_v):n,Math.max(0,o))};return`${c(r)} ± ${c(i)}`}(e,i,r):`${a}\xA0%`;return n<0&&/^[<>]/.test(o)?`${o.startsWith(`<`)?`>`:`<`}-${o.slice(1)}`:n<0&&/[1-9]/.test(o.split(` ± `)[0])?`-${o}`:o}var ry=`M3 7h8`,iy=`M4 2v10M10 2v10`,ay=`M2 7h2M6 7h2M10 7h2`,oy={idle:ry,busy:``,blocked:`M1 7h8M6 4l3 3-3 3M12 2v10`,starved:`M1 7h7M5 4l3 3-3 3M12 2v2M12 6v2M12 10v2`,unattended:`M5 2a2 2 0 1 0 .01 0M1 12.5c0-5.5 8-5.5 8 0M12 2v5M12 9.5v1.5`,unequipped:`M1 7h8v2H1zM2 9v3M8 9v3M12 2v5M12 9.5v1.5`,down:`M2 2l10 10M12 2L2 12`,setup:`M2 6a5 5 0 0 1 9-2M11 1v3H8M12 8a5 5 0 0 1-9 2M3 13v-3h3`,stopped:iy,off:`M9 2a5.5 5.5 0 1 0 3 8A5 5 0 0 1 9 2z`,waiting:``,held:ay,empty:ry,running:``,overrun:ay,working:``,break:`M2 4h7v5a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2zM9 5h2v3H9`,planned_stop:iy,crew:`M7 1.5a2.4 2.4 0 1 0 .01 0M2.5 13c0-6 9-6 9 0`,gear:`M1 5h12v3H1zM2.5 8v3M7 8v3M11.5 8v3`},sy={play:`M3 1l9 6-9 6z`,pause:`M3 1h3v12H3zM8 1h3v12H8z`,back:`M10 2L4 7l6 5zM2 2h1v10H2z`,on:`M4 2l6 5-6 5zM11 2h1v10h-1z`,"stop-back":`M7 2L2 7l5 5zM12 2L7 7l5 5z`,"stop-on":`M2 2l5 5-5 5zM7 2l5 5-5 5z`},cy=`http://www.w3.org/2000/svg`;function ly(){let e=document.createElementNS(cy,`svg`);return e.setAttribute(`viewBox`,`0 0 14 14`),e.setAttribute(`class`,`sign`),e.setAttribute(`aria-hidden`,`true`),e.append(document.createElementNS(cy,`path`)),e}function uy(e,t){let n=t===null?``:oy[t];e.dataset.path!==n&&(e.dataset.path=n,e.firstElementChild.setAttribute(`d`,n),e.classList.toggle(`none`,n===``))}function dy(e,t){return e.split(`≠`).flatMap((e,n)=>n===0?[e]:[function(e){let t=document.createElementNS(cy,`svg`),n=document.createElementNS(cy,`path`);return t.setAttribute(`viewBox`,`0 0 14 14`),t.setAttribute(`class`,`unequal`),t.setAttribute(`role`,`img`),t.setAttribute(`aria-label`,e),n.setAttribute(`d`,`M2 5h10M2 9h10M10 1.5l-6 11`),t.append(n),t}(t),e])}function fy(e){let t=ly();return t.setAttribute(`class`,`hand`),t.firstElementChild.setAttribute(`d`,sy[e]),t}var py=3,my=10,hy=class{#e=new WeakMap;tell(e,t){return t===null?this.#e.delete(e):(this.#e.set(e,t),!0)}of(e){return this.#e.get(e)??null}};function gy({answer:e,better:t,changes:n,replications:r}){let i=n.map((e,t)=>({place:t+1,change:e}));if(e===`not_judged`&&r>1){let e=(e=0)=>t===`lower`?e<0:e>0;return i.filter(({change:{gain:t}})=>t?.verdict===`not_judged`&&e(t.value)).slice(0,py)}if(e!==`one`&&e!==`several`)return[];let a=i.filter(({change:e})=>e.standing===`leading`),o=i.filter(({change:e})=>e.standing!==`leading`&&e.gain?.verdict===`better`);return[...a.slice(0,my),...o.slice(0,Math.max(0,py-a.length))]}function _y(e){let t=new Map;if(e===null)return t;for(let{place:n,change:r}of gy(e))t.has(r.component)||t.set(r.component,{place:n,leads:r.standing===`leading`});return t}function vy(e,{place:t,leads:n}){let r=document.createElement(`i`);return r.className=n?`rank leads`:`rank`,r.append(...dy(String(t),e.fit.verdicts.differs)),r}var yy=e=>e.map(({interval:e})=>e?.half_width??0).find(e=>e>0)??null;function by(e,{unit:t},{gain:n,standing:r}){if(r===`failed`)return e.first.failed;if(n?.value===void 0)return e.first.noValue;if(n.verdict===`no_significant_difference`&&n.value===0)return e.first.noDifference;let i=`${n.value>0?`+`:``}${ny(e,t,n.value,yy(n.accuracy))}`;return n.verdict===`better`?i:n.verdict===`worse`?e.first.worse(i):n.verdict===`not_judged`?e.first.unjudged(i):e.first.mayBeChance(i)}var xy=e=>/^[[{]/.test(e)?null:e.replace(/ parts$/,``);function Sy(e,t,{component:n,what:r,of:i,values:a}){let o=e.first,s=r===`capacity`&&t.byId.get(n)?.type===`Buffer`,c={stops:o.stops,takt:e.takt},l=s?o.places:c[r]??e.parameters[r]??r,[u]=a,[d,f]=[xy(u?.from??`{`),xy(u?.to??`{`)],p=a.length===1&&d!==null&&f!==null?o.fromTo(d,f):o.tenthLess;return`${l}${i===void 0?``:` (${i})`}: ${p}`}var Cy=e=>{let t=e.indexOf(`(`);return t<0?[e,``]:[e.slice(0,t),e.slice(t+1,-1)]};function wy(e,{metric:t,labels:n,better:r}){let[i,a]=Cy(t),o=e.first.metrics[i],s=Object.entries(n).filter(([e,t])=>e!==`resource`&&t!==`mean`).map(([,e])=>e),c=[...o===void 0?[]:[a],...s].filter(e=>e!==``).join(`, `);return e.first.goal(r===`higher`,`${o??t}${c===``?``:` (${c})`}`)}function Ty(e,t,n){return(t===void 0||t.type===`Line`?e.line:t.people>0?e.peopleShare:t.pieces>0?e.pieceShare:e.station)[n]??n}var Ey=`(none)`,e2=(e,t)=>e.metrics.find(({name:e})=>e===t)?.values??[],t2=(e,t)=>e2(e,t).find(({labels:e})=>e===void 0)?.value??null,n2=[`late`,`open`,`on_time`,`not_due`],r2=[`availability`,`performance`,`quality`],i2=[`differs`,`not_judged`,`cannot_tell_yet`,`agrees`],a2=[`Assembly`,`Inspection`,`Machine`,`Split`];function o2(e,t){let n=Object.entries(t);return e?.values.find(({labels:e={}})=>Object.keys(e).filter(e=>e!==`resource`).length===n.length&&n.every(([t,n])=>e[t]===n))}var s2=e=>e?.accuracy.find(({kind:e})=>e===`censored`)?.units_inside??0,c2=e=>e.split(`(`,1)[0],l2=e=>/\((.*)\)$/.exec(e)?.[1]??``;function u2({metrics:e}){let t=e.filter(({name:e,observables:t=[]})=>t.length>0&&!e.startsWith(`order_`));return(t.length>0?t:e.filter(({name:e})=>c2(e)===`throughput`)).flatMap(({name:e,unit:t,values:n})=>n.map(({labels:n})=>({metric:e,unit:t,labels:n})))}var d2=(e,t,n)=>n===null?e.results.noValue:ny(e,t,n,null),f2=(e,{factors:t})=>r2.map(n=>`${e.results.factors[n]} ${d2(e,`share`,t[n])}`.replaceAll(` `,`\xA0`)).join(` · `);function p2(e,{count:t,average:n,never:r}){let{noValue:i,neverCame:a,noneEnded:o}=e.results;return n==null?r?a:t==null?i:o:ny(e,`s`,n,null)}var m2=(e,t)=>t===`undefined`?e.results.nothingToMeasure:t.replaceAll(`_`,` `);function h2(e,{unit:t},{value:n,reason:r}){return n===null&&r!==null?e.results.noValueAs(m2(e,r)):d2(e,t,n)}function g2(e,t,n){return(t?.type===`Line`?e.line:t?.type===`ShiftCalendar`?e.calendar:t?.type===`Operator`?e.peopleShare:t?.type===`Equipment`?e.pieceShare:e.station)[n]??n}function _2(e,t){if(t===void 0||t===`mean`)return null;let{median:n,within:r,longest:i,shortest:a}=e.results.statistics,o=/^p(\d+)$/.exec(t)?.[1];return o===void 0?t===`max`?i:t===`min`?a:t:o===`50`?n:r(o)}function v2(e,t,{date:n,whole:r}){let i=Date.parse(`${n}T00:00:00Z`)/1e3,a=e=>new Date(e*1e3).getUTCFullYear(),o=iv(i,e,a(i)!==a(w0(t.local,0)??i));return r?o:e.results.inPart(o)}var y2=5,b2=(e,t)=>t.length>6?e.results.andOthers(t.slice(0,y2).join(`, `),t.length-y2):t.join(`, `);function x2(e,{stretch:t,warmUp:n,exact:r}){let i=e.results,a=t=>ny(e,`s`,t,null);return`${n===`not_found`?i.tooShort:n===null?i.wholeRun:i.after(a(t.from),a(t.to),n===`found`?i.foundInRun:i.asStated)} ${r?i.exact:e.noErrorBar}`}var S2=({verdict:e})=>i2.find(t=>t===e)??`not_judged`;function C2({checks:e},t){let n=t===void 0?e:e.filter(({metric:e})=>l2(e)===t);return i2.flatMap(e=>n.filter(t=>S2(t)===e))}var w2={differs:`≠`,not_judged:`–`,cannot_tell_yet:`?`,agrees:`=`},T2=e=>{let t=S2(e);return{place:w2[t],leads:t===`differs`}};function E2(e){let t=(e?.parts??[]).flatMap(({checks:e})=>e.filter(e=>S2(e)===`differs`));return new Map(t.map(e=>[l2(e.metric),T2(e)]))}function e4(e,t,{checks:n},r){let{metric:i,row:a,data:o}=r,{factor:s,states:c,statistic:l,label:u}=a,d=c2(i),[f=``,p=``]=u?.split(/=(.*)/s)??[],m=d===`stop_length`&&l===`max`,h=c===void 0?s===void 0?d===`order_completion`?e.fit.finished(p):m?e.results.longestStop:e.results.metrics[d]??i:s===`oee`?`OEE`:e.results.factors[s]:c.map(n=>g2(e,t.byId.get(l2(i)),n)).join(e.fit.or),g=n.filter(e=>e.metric===i&&JSON.stringify(e.row)===JSON.stringify(a));return[h,...[m?null:_2(e,l),f===`order`||p===``?null:p,g.length>1?e.fit.data(o.entity,o.signal):null].filter(e=>e!==null)].join(`, `)}function t4(e,t){let n=e.fit,r=S2(t),i=n.verdicts[r];if(r===`differs`||r===`agrees`)return i;let{reason:a=``,next_step:o,gap_beyond_threshold:s}=t;return a===`not_shown_within`?s===!0?`${i}: ${n.gapTooLarge}`:i:`${i}: ${[...o?.needs??[],a].map(e=>n.reasons[e]).find(e=>e!==void 0)??a.replaceAll(`_`,` `)}`}var n4=(e,t,{value:n,accuracy:r})=>n===void 0?e.results.noValue:ny(e,t,n,yy(r)),r4=(e,{unit:t,simulated:n})=>n4(e,t,n),i4=(e,{unit:t,measured:n})=>n4(e,t,n);function a4(e,{unit:t,gap:n}){if(n===void 0)return e.results.noValue;let r=ny(e,t,n.value,n.half_width===0?null:n.half_width??null);return n.value>0&&/[1-9]/.test(r.split(` ± `)[0])?`+${r}`:r}function o4(e,{unit:t,gap:n,threshold:{relative:r,value:i}}){if(r===void 0)return i===void 0?e.results.noValue:ty(e,t,i);let a=ty(e,`share`,r);return i===void 0?e.fit.ofMeasured(a):`${function(e,t,n,r){let i=Math.min(r??0,Math.abs(n));return ey(ny(e,t,n,i>0?i:null))}(e,t,i,n?.half_width??null)} (${a})`}var s4=86400,c4=(e=``)=>Date.parse(`${e.slice(0,19)}Z`)/1e3;function l4(e,{first:t,last:n=[]}){let[r,i,a]=[t,...n].map(c4);return r===void 0||i===void 0||a===void 0||!Number.isFinite(r+i+a)?null:e.days(rv(r),rv(a-i>s4?a-s4/2:i))}function u4(e,{verdict:t,reason:n,parts:r=[]}){let i=e.fit;if(t!==void 0){let e=e=>e.checks.some(e=>S2(e)===`differs`);return t===`rejected`&&!r.some(t=>t.which===`fitted`&&e(t))?i.rejectedLater:t===`partially_calibrated`&&n===`reaches_limit`?i.reachesLimit:i.calibration[t]??t.replaceAll(`_`,` `)}let a=r.flatMap(e=>e.checks),o=a.length,s=e=>a.filter(e).length,c=s(e=>S2(e)===`differs`),l=s(e=>e.reason===`not_shown_within`),u=s(e=>[`not_judged`,`cannot_tell_yet`].includes(S2(e)))-l;return c>0?[i.differ(c,o),...u===0?[]:[i.unchecked(u,o)]].join(` `):u>0?i.unchecked(u,o):l>0?i.untold(l,o):i.match(o)}var d4=6,f4=.72,p4=.3,m4=.5,h4=.4,g4=60;function _4(e,t,n){let r=Math.min(n,24),i=Math.ceil(r/d4),a=Math.floor(t/d4),o=Math.min(d4,r-a*d4);return[e.x+(t%d4-(o-1)/2)*f4,e.z+(a-(i-1)/2)*f4]}function v4(e,[t,n]){let[r,i]=[e.z+e.front+h4,e.z-e.back-h4],a=e.x-e.left-h4;return n>=r-1e-6?[]:t>a&&n<i?[[a,r],[a,i]]:[[a,r]]}function y4(e,t,n,{time:r,glide:i,calm:a},o,s){e.people.forEach((c,l)=>{let u=g1(c.at,r);if(u<0)return;let{state:d,at:f,station:p}=c,m=l<24,h=_4(t,Math.min(l,23),e.people.length),g=0,_=p[u];_>=0&&(g=o.get(_)??0,o.set(_,g+1));let v=e=>n[p[e]??-1],y=e=>{let t=v(e);return t===void 0?h:function(e,t){let n=Math.max(3,Math.floor((e.left+e.right-.4)/m4)+1);return[e.x-e.left+.2+t%n*m4,e.z+e.front+h4+Math.floor(t/n)*m4]}(t,g)},b=r-f[u],x=e=>{let[t,n]=[u>0?y(u-1):h,y(u)],[r,i]=[u>0?v(u-1):void 0,v(u)];s(...function(e,t){let n=e.slice(1).map((t,n)=>Math.hypot(t[0]-e[n][0],t[1]-e[n][1])),r=t*n.reduce((e,t)=>e+t,0);for(let[t,i]of n.entries()){if(r<=i&&i>0){let[n,a]=[e[t],e[t+1]];return[n[0]+(a[0]-n[0])*r/i,n[1]+(a[1]-n[1])*r/i]}r-=i}return e.at(-1)}([t,...r===void 0||r===i?[]:v4(r,n),...i===void 0||r===i?[]:v4(i,t).reverse(),n],e))};if(d[u]===`walking`){x(a?.5:b4(c,u,r));return}let S=a||u===0?1:Math.min(1,b/i),C=d[u]===`off`||d[u]===`missing`;S>=1&&(C||_<0&&!m)||C&&p[u-1]===-1||x(S)})}function b4({at:e},t,n){let r=n-e[t],i=e[t+1];return i===void 0?1-Math.exp(-r/g4):Math.min(1,r/Math.max(i-e[t],1e-9))}var x4=e=>e<=0?0:e>=1?1:e*e*(3-2*e);function S4(e,t){if(`course`in e)return e.course===`swing`?(1-Math.cos(t*2*Math.PI))/2:e.course===`hold`?x4(Math.min(t,1-t)*5):t;let{steps:n}=e,r=0;for(;r<n.length&&n[r]<=t;)r+=2;if(r===0)return n[1];let[i,a]=[n[r-2],n[r-1]];return r===n.length?a:a+(n[r+1]-a)*x4((t-i)/(n[r]-i))}var C4=3,w4=new Set([`Machine`,`Assembly`,`Split`,`Inspection`]),T4=[0,.09,.2],E4=[1,.62,.2],e3=3,t3=class{#e;#t;#n;constructor({shapes:e,stations:t,units:n,other_units:r}){let i=new Map(Object.entries(e).map(([e,{size:t,work:n,motions:r,parts:i}])=>{let[a,o,s]=t,c=({lit:e,signal:t})=>+(t===!0||(e??!1)!==!1),l=x3(i,r,e=>[T4[e.tone]??0,c(e)]);return[e,{width:a,depth:o,height:s,work:n,motions:r.map((e,t)=>({motion:e,mean:function(e){if(`course`in e)return e.course===`hold`?.8:.5;let{steps:t}=e,n=t[0]*t[1]+(1-t.at(-2))*t.at(-1);for(let e=0;e+2<t.length;e+=2)n+=(t[e+2]-t[e])*(t[e+1]+t[e+3])/2;return n}(e),rises:function(e){if(`course`in e)return 1;let{steps:t}=e,n=t.filter((e,t)=>t%2==1),r=n.map((e,t)=>n[(t+1)%n.length]-e).filter(e=>e!==0);return r.filter((e,t)=>e>0&&r.at(t-1)<0).length}(e),shines:`grow`in e&&i.some(e=>c(e)>0&&e.moves?.includes(t)===!0)})),mesh:l}]}));this.#e=new Map(Object.entries(t).map(([e,t])=>[e,i.get(t)])),this.#t=new Map(Object.entries(n).map(([e,{parts:t}])=>[e,i3(t)])),this.#n=r===void 0?null:i3(r.parts)}station(e){return w4.has(e.type)?this.#e.get(e.id)??null:null}unit(e){return this.#t.get(e)??this.#n}},n3=new t3({shapes:{},stations:{},units:{}}),r3=[.1,.46];function i3(e){let t=x3(e,[],e=>[0,E4[e.tone]]),n=e.flatMap(e=>e.solids.map(e=>_3(g3(e)))),r=_3(n.flatMap(({low:e,high:t})=>[e,t])),i=n.filter(({low:e,high:t})=>t[0]-e[0]>=r3[0]&&t[2]-e[2]>=r3[1]),{low:a,high:o}=(i.length>0?i:n).reduce((e,t)=>t.high[1]>e.high[1]?t:e);return{width:2*Math.max(r.high[0],-r.low[0]),depth:2*Math.max(r.high[2],-r.low[2]),height:r.high[1],mark:[(a[0]+o[0])/2,(a[2]+o[2])/2,o[1]],mesh:t}}var a3=24,o3=1e-5,s3=(e,t,n=1)=>[e[0]+t[0]*n,e[1]+t[1]*n,e[2]+t[2]*n],c3=(e,t)=>s3(e,t,-1),l3=(e,t)=>e[0]*t[0]+e[1]*t[1]+e[2]*t[2],u3=(e,t)=>[e[1]*t[2]-e[2]*t[1],e[2]*t[0]-e[0]*t[2],e[0]*t[1]-e[1]*t[0]],d3=e=>Math.hypot(...e),f3=e=>s3([0,0,0],e,1/(d3(e)||1)),p3=e=>e.reduce((t,n)=>s3(t,n,1/e.length),[0,0,0]),m3=e=>e[0]+e[1]+e[2]>1e-6,h3=e=>Array.from({length:e.length/3},(t,n)=>[e[n*3],e[n*3+2],e[n*3+1]]);function g3(e){if(`block`in e)return h3(e.block);let[t,n,r,i]=h3(e.round),a=(e,t)=>Array.from({length:a3},(n,a)=>{let o=a/a3*2*Math.PI;return s3(s3(e,r,Math.cos(o)*t),i,Math.sin(o)*t)});return[...a(t,1),...a(n,e.taper)]}function _3(e){let t=t=>[0,1,2].map(n=>t(...e.map(e=>e[n])));return{low:t(Math.min),high:t(Math.max)}}var v3=0,y3={right:1,front:2,up:3},b3=4;function x3(e,t,n){let r={corner:[],normal:[],inside:[],look:[],moves:[],index:[]},i=0;for(let a of e){let e=a.moves??[],o=e.some(e=>`axis`in t[e]),s=Array.from({length:C4},(t,n)=>e[n]??-1),c=a.signal===!0?-2:typeof a.lit==`number`?a.lit:-1,l=[...n(a),c,Math.max(0,a.tone-e3+1)],u=(e,t,n)=>(r.corner.push(...e),r.normal.push(...t),r.inside.push(...n),r.look.push(...l),r.moves.push(...s),i++),d=(e,t)=>{let n=e.filter((t,n)=>d3(c3(t,e[(n+1)%e.length]))>o3);if(n.length<3)return;let i=f3(u3(c3(n[1],n[0]),c3(n[2],n[0])));if(l3(i,c3(n[0],t))<0&&(n=n.toReversed(),i=c3([0,0,0],i)),!o&&!m3(i))return;let a=n.map((e,t)=>{let r=f3(c3(n[(t+1)%n.length],e)),i=n.map(t=>d3(u3(r,c3(t,e)))),a=Math.max(...i);return i.map(e=>a>o3?e/a:1)}),s=n.map((e,t)=>u(e,i,[0,1,2,3].map(e=>a[e]?.[t]??1)));for(let e=1;e+1<s.length;e++)r.index.push(s[0],s[e],s[e+1])},f=e=>{let[t,n,i,a]=h3(e.round),s=g3(e),c=[s.slice(0,a3),s.slice(a3)],l=c3(n,t),d=l3(u3(i,a),l)>0,f=(e,t,n)=>{r.index.push(...d?[e,t,n]:[e,n,t])},p=e.taper*Math.max(d3(i),d3(a))<o3,m=Array.from({length:a3},(t,n)=>{let r=n/a3*2*Math.PI,o=s3(s3([0,0,0],i,Math.cos(r)/l3(i,i)),a,Math.sin(r)/l3(a,a));return f3(s3(f3(o),l,(1-e.taper)/d3(o)/l3(l,l)))}),h=c.map((e,t)=>e.map((e,n)=>u(e,m[n],t===0?[0,1,1,1]:[1,+!!p,1,1])));for(let e=0;e<a3;e++){let t=(e+1)%a3;(o||m3(s3(m[e],m[t])))&&(f(h[0][e],h[0][t],h[1][t]),p||f(h[0][e],h[1][t],h[1][e]))}c.forEach((e,r)=>{let i=f3(s3([0,0,0],l,r===0?-1:1));if(r===1&&p||!o&&!m3(i))return;let a=u(r===0?t:n,i,[1,1,1,1]),s=e.map(e=>u(e,i,[0,1,1,1]));for(let e=0;e<a3;e++){let[t,n]=[s[e],s[(e+1)%a3]];r===0?f(a,n,t):f(a,t,n)}})};for(let e of a.solids){if(`round`in e){f(e);continue}let t=g3(e),n=p3(t);d(t.slice(0,4),n),d(t.slice(4),n);for(let e=0;e<4;e++)d([t[e],t[(e+1)%4],t[4+(e+1)%4],t[4+e]],n)}}let{index:a,...o}=r;return{...Object.fromEntries(Object.entries(o).map(([e,t])=>[e,new Float32Array(t)])),index:new Uint16Array(a),...function(e){let[t,n]=[new Float32Array(8),new Float32Array(32)];return e.forEach((e,r)=>{let[i,a,o]=`slide`in e?[v3,e.slide,0]:`axis`in e?[y3[e.axis],e.around,e.degrees*Math.PI/180]:[b3,e.around,e.grow];t[r]=i,n.set([...h3(a)[0],o],r*4)}),{kinds:t,ways:n}}(t)}}var S3=.78,C3=e=>e.type===`Buffer`,w3=e=>![`Source`,`Sink`,`Buffer`,`ShiftCalendar`,`Operator`,`Equipment`].includes(e.type),T3=e=>[`ShiftCalendar`,`Operator`,`Equipment`].includes(e.type),E3=e=>Math.min(e.capacity,20),e6=1.25,t6=1.6,n6=1.1,r6=.15,i6={long:2.4,deep:1.1,gap:.15},a6={Buffer:.7,Source:2,Sink:3.2,Operator:1,Equipment:.4},o6=2.35;function s6(e,t,n){let[r,i]=[t.width/2,t.depth/2],a=i6.long/2,o=i6.gap+i6.deep;e.shape=t,e.plate=n?{dx:r+i6.gap+i6.deep/2,dz:0,width:i6.deep,depth:i6.long}:{dx:0,dz:i+i6.gap+i6.deep/2,width:i6.long,depth:i6.deep},e.left=n?r:Math.max(r,a),e.right=n?r+o:Math.max(r,a),e.back=n?Math.max(i,a):i,e.front=n?Math.max(i,a):i+o}function c6({x:e,z:t,shape:n,plate:r},i,a){if(n===null||r===null)return null;let[o,s]=[n.width/2,n.depth/2],c=Math.max(0,e-o-i,t-s-a),l=Math.min(n.height,e+o-i,t+s-a),u=Math.abs(i-e-r.dx)<r.width/2&&Math.abs(a-t-r.dz)<r.depth/2;return c<=l?i+a+3*l:u?i+a:null}var l6=e=>e!==void 0&&e.type!==`Line`;function u6(e,t=new Map,n=n3){let{parts:r}=e,i=(e,t)=>e*r.length+t,a=r.filter(e=>e.type!==`Line`&&!T3(e)).map(e=>e.index),o=e.flows.map(e=>[e.from,e.to]),s=r.map(()=>[]),c=r.map(()=>[]);for(let[e,t]of o)s[e].push(t),c[t].push(e);let l=function(e,t,n,r,i){let a=new Set(e.flows.filter(e=>e.rework).map(e=>i(e.from,e.to))),o=new Map,s=e=>{let t=[[e,0]];for(o.set(e,1);t.length>0;){let e=t[t.length-1],[r,s]=e,c=n[r][s];c===void 0?(o.set(r,2),t.pop()):(e[1]++,a.has(i(r,c))||(o.get(c)===1?a.add(i(r,c)):o.has(c)||(o.set(c,1),t.push([c,0]))))}};for(let e of t)r[e].length===0&&!o.has(e)&&s(e);for(let e of t)o.has(e)||s(e);return a}(e,a,s,c,i),u=(e,t)=>!l.has(i(e,t)),d=r.map(e=>{let t=C3(e)?E3(e)*S3/2:e.type===`Sink`?1.45:e6,r=C3(e)?.4:e6,i={x:0,z:0,shape:null,plate:null,left:t,right:t,back:r,front:r,turned:!1,trays:[],trayOf:new Map},a=n.station(e);return a!==null&&s6(i,a,!1),i}),f=e=>d[e].shape?.height??a6[r[e].type]??o6,p=e=>Math.max(0,...e.map(f)),m=e=>e.some(e=>d[e].plate!==null),h=(e,t,n)=>m(e)?Math.max(n,t):n,g=new Set,_=new Map,v=0;for(let e of h6(a,s,c))v=y(e,v);function y(e,t){let n=function(e,t,n){let r=[],i=new Set;for(let a of e){if(i.has(a))continue;i.add(a);let e=[[a,0]];for(;e.length>0;){let a=e[e.length-1],o=t[a[0]][a[1]++];o===void 0?(r.push(a[0]),e.pop()):!i.has(o)&&n(a[0],o)&&(i.add(o),e.push([o,0]))}}let a=new Set(e),o=[];for(;a.size>0;){let i=new Map,s=new Map;for(let e of r){if(!a.has(e))continue;let r=0;for(let o of t[e]){let t=a.has(o)&&n(e,o)?i.get(o)??0:0;t>r&&(r=t,s.set(e,o))}i.set(e,r+1)}let c=-1;for(let t of e)a.has(t)&&(c<0||i.get(t)>i.get(c))&&(c=t);let l=[];for(let e=c;e!==void 0;e=s.get(e))l.push(e);for(let e of l)a.delete(e);o.push(l)}return o}(e,s,u),a=n.shift()??[],l=new Set(a),v=[],y=[];for(let e of n){let t=c[e[0]].filter(t=>!e.includes(t)),n=s[e[e.length-1]].filter(t=>!e.includes(t));t.length===0&&n.length===1&&l.has(n[0])?v.push({chain:e,to:n[0]}):y.push({chain:e,from:t,to:n})}for(let{to:e}of v){let t=d[e];r[e].type!==`Assembly`||t.trays.length>0||(t.trays.push({dx:0,dz:-t.back-n6/2,side:`back`}),t.back+=n6)}a.forEach((e,t)=>{let n=d[e];r[e].type===`Assembly`&&t!==0&&(n.trays.push({dx:-n.left-n6/2,dz:0,side:`left`}),n.left+=n6)});let b=new Map,x=m(e);if(x)for(let t of e)g.add(t);let S=Math.max(...a.map(e=>d[e].back)),C=0;for(let{chain:e,to:t}of v){for(let t of e){let e=d[t];e.turned=!0,e.shape!==null&&s6(e,e.shape,!0),C3(r[t])&&(e.back=e.front=e.left,e.left=e.right=.4)}let n=Math.max(e6,...e.map(e=>d[e].left)),i=Math.max(e6,...e.map(e=>d[e].right)),o=b.get(t),s=o===void 0?0:o.right+h(o.all,p(e),.9)+n;b.set(t,{left:o?.left??n,right:s+i,all:[...o?.all??[],...e]});let c=-(x?S:d[t].back),l=p(a);for(let t of e.toReversed()){let e=d[t];c-=h([t],l,1.7)+e.front,e.x=s,e.z=c,c-=e.back,l=f(t)}C=Math.min(C,c)}let w=0,T=-1/0,E=[],D=[];a.forEach((e,t)=>{let n=d[e];if(t>0){let i=a[t-1],o=r[e].line,s=o>=0&&o===r[i].line?1.3:o>=0||r[i].line>=0?2.3:1.6,{shape:c}=d[i],l=(n.shape===null?e6:n.shape.depth/2)-(c?.depth??0)/2-i6.gap;w+=d[i].right+h([i],Math.min(f(e),l),s)+n.left}let i=b.get(e),o=(i?.all??[]).map(e=>d[e]);i!==void 0&&x?(w=Math.max(w,T+h(E,p(i.all),.9)+i.left),T=w+i.right,E=i.all):w+=function(e,t,n){let[r,i]=[!1,0];for(let a of e)for(let e of n){if(a.z-a.back>=e.z+e.front||e.z-e.back>=a.z+a.front)continue;let n=e.x+e.right-(t+a.x-a.left);n>1e-6&&(r=!0),i=Math.max(i,n+.9)}return r?i:0}([n,...o],w,D),n.x=w;for(let e of o)e.x+=w;D.push(n,...o)});let O=[],k=[],A=Math.max(0,...a.map(e=>d[e].front-e6)),j=Math.max(...a.map(e=>d[e].shape===null?e6:d[e].front))+r6;for(let{chain:e,from:t,to:n}of y){let r=e.reduce((e,t)=>e+d[t].left+d[t].right+1.6,0),i=t.map(e=>d[e].x),a=n.map(e=>d[e].x),o=(i.length>0&&a.length>0?(Math.min(...i)+Math.max(...a))/2:i.length>0?Math.max(...i)+r/2+1:a.length>0?Math.min(...a)-r/2:r/2)-r/2,s=g6(O,o,o+r);(k[s]??=[]).push(...e);let c=o;for(let t of e){let e=d[t];c+=.8+e.left,e.x=c,c+=e.right+.8}}let M=A,N=[...a];k.forEach((e,t)=>{let n=Math.max(e6,...e.map(e=>d[e].back)),r=t===0?5.4-2*e6:5-2*e6;M+=n-e6+h(N,p(e),r)-r;let i=5.4+t*5+M;for(let t of e)d[t].z=i,j=Math.max(j,i+(d[t].shape===null?e6:d[t].front)+r6);M+=Math.max(0,...e.map(e=>d[e].front-e6)),N.push(...e)});let ee=new Set(e),P=([e,t])=>Math.abs(d[e].x-d[t].x),te=o.filter(([e,t])=>!u(e,t)&&ee.has(e)&&d[e].z===0&&d[t].z===0).sort((e,t)=>P(e)-P(t)),F=[];for(let[e,t]of te){let n=g6(F,Math.min(d[e].x,d[t].x),Math.max(d[e].x,d[t].x));_.set(i(e,t),3.9+n*1.5+A),j=Math.max(j,4.6+n*1.5+A)}let ne=t-C+(x?Math.max(0,...e.map(e=>f(e)-(d[e].z-d[e].back-C)-3)):0);for(let t of e)d[t].z+=ne;for(let[e,t]of te)_.set(i(e,t),_.get(i(e,t))+ne);return ne+j+3}let b=new Set,x=e=>{let n=t.get(e.id);n!==void 0&&l6(e)&&(b.add(e.index),d[e.index].x=n.x,d[e.index].z=n.y)},S=r.filter(T3);for(let e of S)ub(e,d[e.index]);r.forEach(x);let C=S.filter(e=>b.has(e.index)).map(e=>d[e.index]);for(let e of f6(a,d,f,b))b.add(e);let w=[...a.map(e=>d[e]),...C],T=[...b].map(e=>d[e]),E=function(e){let t=e.toSorted((e,t)=>e.x-t.x),n=Math.max(0,...e.map(e=>Math.max(e.left,e.right))),r=e=>{let[n,r]=[0,t.length];for(;n<r;){let i=n+r>>1;t[i].x<e?n=i+1:r=i}return n};return e=>{let i=e.map(([e])=>e);return t.slice(r(Math.min(...i)-n),r(Math.max(...i)+n))}}(w),D=o.map(([e,t])=>{let[n,a]=[d[e],d[t]],o=g.has(e),s=function(e,t,n){let r=e.x+e.right+r6,i=e.z+e.front+r6,a=t.x-t.left-r6,o=t.z-t.back-r6;if(n!==void 0){let r=e.x+.5,a=t.x-.5;return[[r,i],[r,n],[a,n],[a,t.z+t.front+r6]]}if(e.turned)return t.turned||Math.abs(e.x-t.x)<.01?[[e.x,i],[t.x,o]]:[[e.x,i],[e.x,o-.75],[t.x+.4,o-.75],[t.x+.4,o]];if(Math.abs(e.z-t.z)<.01)return[[r,e.z],[a,t.z]];if(t.z>e.z){let n=e.x+e.right+.8;if(t.x-t.left>n)return[[r,e.z],[n,e.z],[n,t.z],[a,t.z]];if(e.x>t.x-t.left-.5&&e.x<t.x+t.right+.5){let n=Math.min(t.x+t.right-.3,Math.max(t.x-t.left+.3,e.x));return[[n,i],[n,o]]}return[[e.x,i],[e.x,t.z],[e.x<t.x?a:t.x+t.right+r6,t.z]]}let s=t.x-t.left-.8;return[[e.x+e.right<s?r:e.x-e.left-r6,e.z],[s,e.z],[s,t.z],[a,t.z]]}(n,a,_.get(i(e,t)));return function(e,t,n){let r=[0];for(let e=1;e<n.length;e++)r.push(r[e-1]+Math.hypot(n[e][0]-n[e-1][0],n[e][1]-n[e-1][1]));let i=r[r.length-1],a=Math.max(1,Math.round(i/.5));return{from:e,to:t,points:n,distance:r,length:i,steps:Array.from({length:a},(e,t)=>{let o=(t+.5)/a,s=o*i,c=1;for(;c<n.length-1&&s>r[c];)c++;let[l,u]=n[c-1],[d,f]=n[c],p=(s-r[c-1])/(r[c]-r[c-1]||1);return[l+(d-l)*p,u+(f-u)*p,o]})}}(e,t,!b.has(e)&&!b.has(t)&&_6(s,o?E(s):T)===0?s:function(e,t,n,r,i,a){let o=t.turned?`front`:`right`,s=t.turned&&r.trays.some(e=>e.side===`back`),c=r.turned||s?`back`:`left`,l=Object.keys(v6),u=C3(e)?[o]:l,d=C3(n)?[c]:l,f=[],p=1/0;for(let e of u)for(let n of d){let[a,s]=b6(t,e),[l,u]=b6(r,n),d=[s[0],u[0],(s[0]+u[0])/2,Math.min(t.x-t.left,r.x-r.left)-1.2,Math.max(t.x+t.right,r.x+r.right)+1.2],m=[s[1],u[1],(s[1]+u[1])/2,Math.min(t.z-t.back,r.z-r.back)-1.2,Math.max(t.z+t.front,r.z+r.front)+1.2],h=[...d.map(e=>[[e,s[1]],[e,u[1]]]),...m.map(e=>[[s[0],e],[u[0],e]])];for(let t of h){let r=x6([a,s,...t,u,l]);if(r===null)continue;let d=(r.length-2)*S6+(e===o?0:C6)+(n===c?0:C6);for(let e=1;e<r.length;e++)d+=Math.abs(r[e][0]-r[e-1][0])+Math.abs(r[e][1]-r[e-1][1]);d>=p||(d+=_6(r,i)*w6)>=p||(p=d,f=r)}}return p<w6||!a?f:nb(b6(t,o),b6(r,c),i)??f}(r[e],n,r[t],a,w,o))}),O=new Map(D.map(e=>[i(e.from,e.to),e]));for(let e of r)e.type===`Line`&&cb(e,d);return function(e,t,n,r){for(let i of e.parts){let a=t[i.index];if(i.type!==`Assembly`||i.makes<0||a.trays.length===0)continue;let o=a.trays.find(e=>e.side===`back`),s=a.trays.find(e=>e.side===`left`),c=new Set;for(let a of n[i.index])if(r(a,i.index)&&t[a].turned)for(let t of lb(e,n,a))c.add(t);for(let t of e.needs[i.makes]??[]){let e=c.has(t.material)?o??s:s??o;e!==void 0&&a.trayOf.set(t.material,e)}}}(e,d,c,u),function(e,t,n){let r=[[...e.filter(e=>e.type===`ShiftCalendar`),...e.filter(e=>e.type===`Operator`)],e.filter(e=>e.type===`Equipment`)].filter(e=>e.length>0);if(r.length===0)return;let i=db(t.filter((t,n)=>!T3(e[n])));for(let[e,a]of r.entries()){let r=i.left;for(let o of a){let a=t[o.index];n.has(o.index)||([a.x,a.z]=[r+a.left,i.back-5-8*e]),r+=a.left+a.right+t6+(o.type===`ShiftCalendar`?0:1)}}}(r,d,b),f6(S.map(e=>e.index),d,f,b),{places:d,paths:D,pathOf:O,bounds:db(d)}}var d6=.9;function f6(e,t,n,r){let i=[...r],a=e.filter(e=>!r.has(e)&&i.some(n=>!sb(t[e],t[n],-1e-6)));for(let r of a){let a=t[r],o=p6(a,e.filter(e=>e!==r).map(e=>t[e])),s=ib(a.x,a.z,(e,s)=>{if(!o(e,s))return!1;let c={...a,x:e,z:s};return i.every(e=>!m6(t[e],n(e),c)&&!m6(c,n(r),t[e]))});s!==null&&([a.x,a.z]=s)}return a}function p6(e,t){let n=2*ab+1,r=new Uint8Array(n*n),[i,a]=[Math.round(e.x/rb)-ab,Math.round(e.z/rb)-ab],o=(e,t)=>Math.max(0,Math.floor(e/rb)+1-t),s=(e,t)=>Math.min(n,Math.ceil(e/rb)-t);for(let{x:c,z:l,left:u,right:d,back:f,front:p}of t){let t=o(l-f-e.front-d6,a),m=s(l+p+e.back+d6,a);if(t>=m)continue;let h=s(c+d+e.left+d6,i);for(let a=o(c-u-e.right-d6,i);a<h;a++)r.fill(1,a*n+t,a*n+m)}return(e,t)=>r[(Math.round(e/rb)-i)*n+Math.round(t/rb)-a]===0}function m6(e,t,n){return Math.max(0,e.x-e.left-n.x-n.right,e.z-e.back-n.z-n.front)<Math.min(t,e.x+e.right-n.x+n.left,e.z+e.front-n.z+n.back)}function h6(e,t,n){let r=new Set,i=[];for(let a of e){if(r.has(a))continue;let e=[a];r.add(a);for(let i=0;i<e.length;i++)for(let a of[...t[e[i]],...n[e[i]]])r.has(a)||(r.add(a),e.push(a));i.push(e.sort((e,t)=>e-t))}return i}function g6(e,t,n){let r=0;for(;e[r]?.some(([e,r])=>e<n+1&&r>t-1);)r++;return(e[r]??=[]).push([t,n]),r}function _6(e,t){let n=0;for(let r of t)for(let t=1;t<e.length;t++){let[i,a]=e[t-1],[o,s]=e[t];Math.max(i,o)<=r.x-r.left||Math.min(i,o)>=r.x+r.right||Math.max(a,s)<=r.z-r.back||Math.min(a,s)>=r.z+r.front||n++}return n}var v6={right:[1,0],left:[-1,0],front:[0,1],back:[0,-1]},y6=.7;function b6(e,t){let[n,r]=v6[t],i=e.x+n*((n>0?e.right:e.left)+r6),a=e.z+r*((r>0?e.front:e.back)+r6);return[[i,a],[i+n*y6,a+r*y6]]}function x6(e){let t=[];for(let n of e){let e=t[t.length-1];if(e!==void 0&&Math.abs(e[0]-n[0])<1e-6&&Math.abs(e[1]-n[1])<1e-6)continue;let r=t[t.length-2];if(e!==void 0&&r!==void 0){let[i,a]=[e[0]-r[0],e[1]-r[1]],[o,s]=[n[0]-e[0],n[1]-e[1]];if(Math.abs(i*s-a*o)<1e-6){if(i*o+a*s<0)return null;t.pop()}}t.push(n)}return t}var S6=1.2,C6=2.5,w6=1e3,T6=.5,E6=40,eb=[[1,0],[-1,0],[0,1],[0,-1]],tb=e=>e^1;function nb([e,t],[n,r],i){let[a,o]=[(t[0]+r[0])/2,(t[1]+r[1])/2],s=e=>Math.hypot(e.x-a,e.z-o),c=i.toSorted((e,t)=>s(e)-s(t)).slice(0,E6),l=e=>[...new Set(e)].sort((e,t)=>e-t),u=l([t[0],r[0],...c.flatMap(e=>[e.x-e.left-T6,e.x+e.right+T6])]),d=l([t[1],r[1],...c.flatMap(e=>[e.z-e.back-T6,e.z+e.front+T6])]),f=(e,t,n)=>(e*d.length+t)*eb.length+n,p=new Float64Array(f(u.length,0,0)).fill(1/0),m=new Int32Array(p.length).fill(-1),h=(e,t)=>eb.findIndex(([n,r])=>n===Math.sign(t[0]-e[0])&&r===Math.sign(t[1]-e[1])),g=f(u.indexOf(t[0]),d.indexOf(t[1]),h(e,t)),_=h(r,n);p[g]=0;let v=[g];for(;v.length>0;){let t=v.reduce((e,t)=>p[t]<p[e]?t:e);v=v.filter(e=>e!==t);let i=t%eb.length,a=Math.floor(t/eb.length),[o,s]=[Math.floor(a/d.length),a%d.length],l=[u[o],d[s]];if(l[0]===r[0]&&l[1]===r[1]&&i!==tb(_)){let r=[n];for(let e=t;e>=0;e=m[e]){let t=Math.floor(e/eb.length);r.push([u[Math.floor(t/d.length)],d[t%d.length]])}return x6([...r,e].toReversed())}eb.forEach(([e,n],r)=>{let[a,h]=[u[o+e],d[s+n]];if(a===void 0||h===void 0||r===tb(i))return;let g=f(o+e,s+n,r),_=p[t]+Math.abs(a-l[0])+Math.abs(h-l[1])+(r===i?0:S6);_>=p[g]||_6([l,[a,h]],c)>0||(p[g]===1/0&&v.push(g),p[g]=_,m[g]=t)})}return null}var rb=.5;function ib(e,t,n){let[r,i]=[Math.round(e/rb),Math.round(t/rb)],a=1/0,o=null;for(let s=1;s<ab&&s*rb<=a;s++)for(let c=-s;c<=s;c++)for(let l=-s;l<=s;l+=Math.abs(c)===s?1:2*s){let[s,u]=[(r+c)*rb,(i+l)*rb],d=Math.sqrt((s-e)**2+(u-t)**2);d>=a||!n(s,u)||(a=d,o=[s,u])}return o}var ab=200;function ob(e,t,n){let r=t.places[n],i=e.parts.filter(e=>e.index!==n&&l6(e)).map(e=>t.places[e.index]);return(e,t)=>i.every(n=>sb({...r,x:e,z:t},n,0))}var sb=(e,t,n)=>e.x-e.left-n>=t.x+t.right||e.x+e.right+n<=t.x-t.left||e.z-e.back-n>=t.z+t.front||e.z+e.front+n<=t.z-t.back;function cb(e,t){let n=e.stations.map(e=>t[e]),r=t[e.index],i=db(n);r.x=(i.left+i.right)/2,r.z=(i.back+i.front)/2,r.left=r.right=(i.right-i.left)/2+.75,r.back=r.front=(i.front-i.back)/2+.8}function lb(e,t,n){let r=new Set,i=new Set([n]),a=[n];for(let n of a){let o=e.parts[n];if(o.makes>=0)r.add(o.makes);else for(let e of t[n])i.has(e)||(i.add(e),a.push(e))}return r}function ub(e,t){let{across:n,deep:r}=e.people+e.pieces>0?function(e){let t=Math.min(e,24),[n,r]=[Math.min(d4,t),Math.ceil(t/d4)];return{across:Math.max(.9,n*f4/2+p4),deep:Math.max(.6,r*f4/2+p4)}}(e.people+e.pieces):{across:.9,deep:.9};t.left=t.right=n,t.back=t.front=r}function db(e){let t={left:1/0,right:-1/0,back:1/0,front:-1/0};for(let n of e)t.left=Math.min(t.left,n.x-n.left),t.right=Math.max(t.right,n.x+n.right),t.back=Math.min(t.back,n.z-n.back),t.front=Math.max(t.front,n.z+n.front);return t}var fb=[[0,1],[0,-1],[-1,0],[1,0]],pb=[[1,0],[0,1],[a,i],[a,-i]],mb=.23,hb=2,gb=64,_b=1.6,vb=12,yb=2*pb.length;function bb(e,t,n){pb.forEach(([r,i],a)=>{let[o,s]=[1/0,-1/0];for(let e=0;e<n.length;e+=2){let t=r*n[e]+i*n[e+1];o=Math.min(o,t),s=Math.max(s,t)}e[t*yb+2*a]=o,e[t*yb+2*a+1]=s})}var xb=(e,t)=>e.left<t.left+t.width&&t.left<e.left+e.width&&e.top<t.top+t.height&&t.top<e.top+e.height,Sb={dx:0,dy:0,way:-1},Cb=class{#e;#t=[];#n=new Float64Array;#r=0;#i=new Float64Array;#a=0;#o=0;#s=gb;#c=new Float64Array(yb);#l=new Int32Array;#u=0;looked=0;constructor(e){this.#e=e}#d({places:e}){this.#t=e;let t=e.flatMap(({x:e,z:t,plate:n})=>{if(n===null)return[];let r=[-1,1].flatMap(r=>[-1,1].flatMap(i=>[0,mb].flatMap(a=>{let[o,s]=D(e+n.dx+r*n.width/2,t+n.dz+i*n.depth/2,a);return[o,-s]}))),i=new Float64Array(yb);return bb(i,0,r),[i]});t.sort((e,t)=>e[0]-t[0]),this.#r=t.length,this.#n=new Float64Array(t.length*yb),t.forEach((e,t)=>{this.#n.set(e,t*yb)}),this.#i=new Float64Array(t.length*yb),this.#l=new Int32Array(t.length),this.#a=Math.max(0,...t.map(e=>e[1]-e[0]))}get any(){return this.#r>0}look(e,{width:t,height:n}){this.#t!==this.#e.places&&this.#d(this.#e);let[r,i]=D(e.x,e.z),[a,o]=[t/2-r*e.zoom,n/2+i*e.zoom];this.#s=Math.max(gb,_b*e.zoom),this.#o=this.#a*e.zoom,this.looked=0;for(let t=0;t<pb.length;t++){let n=pb[t][0]*a+pb[t][1]*o;for(let r=2*t;r<this.#i.length;r+=yb)this.#i[r]=this.#n[r]*e.zoom+n,this.#i[r+1]=this.#n[r+1]*e.zoom+n}}covered(e){this.#f(e);for(let t=this.#p(e.left);t<this.#r&&this.#i[t*yb]<e.left+e.width;t++)if(this.#m(t,0,0,0))return!0;return!1}giveWay(e,t,n,r){if(!this.covered(e))return Sb;let i=-1,a=0,o=1/0;for(let s=0;s<fb.length;s++){let[c,l]=fb[s],u=this.#h(e,c,l,r?1/0:this.#s);if(u===1/0)continue;let d={...e,left:e.left+c*u,top:e.top+l*u},f=u+(t.some(e=>xb(d,e))?2*this.#s:0)-(s===n?vb:0);f<o&&([i,a,o]=[s,u,f])}return i<0?null:{dx:fb[i][0]*a,dy:fb[i][1]*a,way:i}}#f({left:e,top:t,width:n,height:r}){bb(this.#c,0,[e,t,e+n,t,e,t+r,e+n,t+r])}#p(e){let t=0,n=this.#r;for(;t<n;){let r=t+n>>1;this.#i[r*yb]>e-this.#o?n=r:t=r+1}return t}#m(e,t,n,r){this.looked++;for(let i=0;i<pb.length;i++){let a=(pb[i][0]*t+pb[i][1]*n)*r,o=e*yb+2*i;if(this.#c[2*i]+a>=this.#i[o+1]||this.#i[o]>=this.#c[2*i+1]+a)return!1}return!0}#h({left:e,top:t,width:n,height:r},i,a,o){let[s,c]=[i<0?e-o:e,e+n+(i>0?o:0)],[l,u]=[a<0?t-o:t,t+r+(a>0?o:0)];this.#u=0;for(let e=this.#p(s);e<this.#r&&this.#i[e*yb]<c;e++){this.looked++;let[t,n]=[this.#i[e*yb+2],this.#i[e*yb+3]];this.#i[e*yb+1]>s&&t<u&&n>l&&(this.#l[this.#u++]=e)}let d=0;for(let e=!0;e;){e=!1;for(let t=0;t<this.#u;t++){let n=this.#l[t];if(this.#m(n,i,a,d)){if(e=!0,(d+=this.#g(n,i,a,d)+hb)>o)return 1/0;this.#l[t--]=this.#l[--this.#u]}}}return d}#g(e,t,n,r){let i=1/0;for(let a=0;a<pb.length;a++){let o=pb[a][0]*t+pb[a][1]*n,s=e*yb+2*a;o>0?i=Math.min(i,(this.#i[s+1]-this.#c[2*a])/o-r):o<0&&(i=Math.min(i,(this.#c[2*a+1]-this.#i[s])/-o-r))}return i}};function wb({waits:e},t){return e.wait[g1(e.at,t)]??null}var Tb=[`advance`,`lineEmpty`,`lineChangeover`],Eb=4;function e8(e,t,n){let r=t.components[e.index],i=r.station,a=i.state[_1(i,n)],o=wb(r,n)?.reason;return o===`room`?`blocked`:Tb.find(e=>e===o)??a}var t8=(e,{since:t,over:n},r)=>n?e.over(sv(r-t)):sv(r-t);function n8(e,t,n){let r=r8.find(([e])=>e===n)?.[1];return r===void 0?t.stops[n]?.stop??null:e.tasks[r]}var r8=[[-2,`repair`],[-3,`changeover`],[-4,`load`],[-5,`cycle`],[-6,`unload`]];function i8(e,t,n,r){let{station:i,line:a,calendar:o,crew:s,gear:c}=n.components[t.index];if(s!==null)return function(e,t,n){let r=r0(t,n),i=t.people.length,a=c1.filter(e=>r[e]>0).map(t=>e.group[t](r[t])),o=i-r.off-r.missing===0&&i>0,s=[...o?[]:[e.freeOf(r.free,i-r.missing)],...r.missing>0?[e.group.missing(r.missing)]:[]].join(`, `);return{sign:o?`off`:`crew`,words:a.join(`, `),brief:o&&r.missing===0?e.group.off(i):s,stop:null,since:0,over:!1,quiet:!0}}(e,s,r);if(c!==null)return function(e,t,n){let r=c0(t,n);return{sign:`gear`,words:l1.filter(e=>r[e]>0).map(t=>e.pieces[t](r[t])).join(`, `),brief:e.freeOf(r.free,t.pieces.length),stop:null,since:0,over:!1,quiet:!0}}(e,c,r);if(i!==null){let a=_1(i,r),o=i.state[a],s=e8(t,n,r),c=n8(e,t,i.stop[a]),l=c===null?e.station[s]:`${e.station[s]}: ${c}`;return{sign:o,words:l,brief:s===`lineEmpty`||s===`lineChangeover`?e.short[s]:l,stop:c,...function(e,t,n){let{station:r,waits:i}=t.components[e.index],a=r.since[_1(r,n)],o=g1(i.at,n),s=i.wait[o]?.reason;if(e.line<0||s===void 0)return{since:a,over:!1};for(;o>0&&i.wait[o-1]?.reason===s;)o--;let c=i.at[o];return s===`unit`&&a>=c?{since:a,over:!1}:{since:c,over:o===0&&c>0&&c<=t.from}}(t,n,r),quiet:o===`busy`}}if(a!==null){let t=_1(a,r),n=a.state[t];return{sign:n,words:e.line[n],brief:e.line[n],stop:null,since:a.since[t],over:!1,quiet:n===`running`}}if(o!==null){let t=_1(o,r),n=o.state[t];return{sign:n,words:e.calendar[n],brief:e.calendar[n],stop:null,since:o.since[t],over:!1,quiet:!1}}return null}var a8=({crew:e},t,n)=>e===null?0:n0(e,n).filter(e=>e.station===t).length,o8=11,s8=46,c8=24,l8=class{#e;#t;#n;#r;#i;#a;#o;#s;constructor(e,t,n,r,i,a){this.#s=a,this.#e=e,this.#t=n,this.#n=r,this.#i=t.parts,this.#r=t.parts.map(()=>void 0),this.#a=i,this.#o=new Cb(n),e.replaceChildren()}update(e,t,n,r,i,a){this.#e.classList.toggle(`far`,n.zoom<o8),this.#e.classList.toggle(`close`,n.zoom>s8);let o=n.zoom<o8;if(o&&this.#s.size===0)return!0;let s=0,c=[];for(let l of this.#i){if(o&&!this.#s.has(l.id))continue;let[u,d]=this.#d(l,n,r,i===l.index),f=u>-90&&d>-30&&u<r.width+90&&d<r.height+20&&a(l.index),p=this.#r[l.index];if(p===void 0){if(!f||++s>c8)continue;p=this.#r[l.index]=this.#u(l)}if(p.shown!==f&&(p.shown=f,p.button.hidden=!f),!f)continue;let{sign:m,detail:h,tone:g}=this.#p(l,e,t);uy(p.sign,m);let _=`label ${g}${i===l.index?` selected`:``}${this.#s.has(l.id)?` first`:``}`;(p.detail.textContent!==h||p.button.className!==_)&&(p.detail.textContent=h,p.button.className=_),[p.x,p.y]=[u,d+3],c.push(p)}return this.#c(c,n,r,i),s<=c8}#c(e,t,n,r){this.#o.look(t,n);let{any:i}=this.#o,a=t.zoom>s8?`close`:t.zoom<o8?`far`:``;for(let t of e)(i||t.part.index===r)&&u8(t,a);let o=[],s=[];for(let t of e){let e=r===t.part.index,{x:a}=t;if(e&&t.part.type!==`Line`){let e=t.width/2,r=Math.max(0,Math.min(n.width,a));a=Math.max(e,Math.min(n.width-e,r))+a-r}if(t.x=a,i){let[e,n,r,i]=this.#f(t.part),c={left:a+e+r*t.width,top:t.y+n+i*t.height,width:t.width,height:t.height};if(this.#o.covered(c)){s.push([t,c]);continue}o.push(c)}t.way=-1,this.#l(t,0,0)}for(let[e,t]of s){let n=this.#o.giveWay(t,o,e.way,e.part.index===r);n===null?e.button.style.visibility=`hidden`:(e.way=n.way,o.push({...t,left:t.left+n.dx,top:t.top+n.dy}),this.#l(e,n.dx,n.dy))}}#l({part:e,button:t,x:n,y:r},i,a){let[o,s,c,l]=this.#f(e),[u,d]=[Math.round(n+i)+o,Math.round(r+a)+s];t.style.visibility=``,t.style.transform=`translate(${String(u)}px, ${String(d)}px) translate(${String(c*100)}%, ${String(l*100)}%)`}#u(e){let t=document.createElement(`button`),n=document.createElement(`b`),r=ly(),i=document.createElement(`span`),a=this.#s.get(e.id);return a!==void 0&&n.append(vy(this.#n,a)),n.append(r,e.id),t.append(n,i),t.addEventListener(`click`,()=>{this.#a.select(e.index)}),t.addEventListener(`dblclick`,()=>{this.#a.goTo(e.index)}),this.#e.append(t),{part:e,button:t,sign:r,detail:i,shown:!0,width:0,height:0,measured:``,x:0,y:0,way:-1}}#d(e,t,n,r){let i=this.#t.places[e.index],a=(e,r,i=0)=>k(t,n,e,r,i);if(e.type===`Line`)return a(i.x+i.right,i.z-i.back);let{shape:o}=i;if(i.turned&&o!==null)return a(i.x,i.z,o.height+(o.width+o.depth)/4+.15);if(i.turned)return C3(e)?a(i.x+1.3,i.z):a(i.x,i.z-1.9,1.4);if(e.type===`ShiftCalendar`)return a(i.x,i.z+.7);if(e.type===`Equipment`){let[e]=a(i.x,i.z-i.back);return[e,a(i.x-i.left,i.z-i.back)[1]]}let s=C3(e)?.8:e.type===`Sink`?2:e.line>=0?i.front+1.5:i.front+.3;return a(i.x,i.z+s+(r&&t.zoom>40?1.1:0))}#f(e){return e.type===`Line`?[12,0,0,-.6]:e.type===`Equipment`||this.#t.places[e.index].turned&&!C3(e)?[0,0,-.5,-1]:[0,0,-.5,0]}#p(e,t,n){if(t===null)return{sign:null,detail:``,tone:``};let r=t.components[e.index];if(C3(e))return{sign:null,detail:`${String(E1(r,n))}/${String(e.capacity)}`,tone:`always`};if(e.type===`Sink`)return{sign:null,detail:String(e0(r,n)),tone:`always`};let i=i8(this.#n,e,t,n);if(i===null)return{sign:null,detail:``,tone:``};let{sign:a,stop:o}=i,s=a===`unattended`||a===`unequipped`,c=s?i.brief:o??i.brief,l=r.station!==null&&!s&&(a===`down`||a===`setup`||o!==null);return{sign:a,detail:l?`${c} ${t8(this.#n,i,n)}`:c,tone:a===`down`?`always down`:l||s||r.station===null?`always`:``}}};function u8(e,t){let{button:n,detail:r,sign:i}=e,a=`${String(r.textContent.length)} ${n.className} ${i.getAttribute(`class`)??``} ${t}`;e.measured!==a&&(e.measured=a,[e.width,e.height]=[n.offsetWidth,n.offsetHeight])}async function d8(e){try{return await navigator.clipboard.writeText(e.textContent),!0}catch{getSelection()?.selectAllChildren(e);let t=document.execCommand(`copy`);return t&&getSelection()?.removeAllRanges(),t}}var f8=e=>e.slice(Math.max(e.lastIndexOf(`/`),e.lastIndexOf(`\\`))+1),p8=(e,t)=>e===t||f8(e)===f8(t)&&/^([/\\]|[A-Za-z]:)/.test(e);function m8(e,t,n){let{file:r,line:i,path:a,message:o,found:s,allowed:c,example:l,fix:u,time:d}=n,f=[r===void 0||p8(r,t)?``:r,i===void 0?``:e.inLine(i),a??``].filter(e=>e!==``),p=[f.length===0?o:`${f.join(`, `)}: ${o}`],m=e=>e===void 0||o.includes(e),h=[m(s)?``:e.found(s),m(c)?``:e.allowed(c),m(l)?``:e.example(l),d===void 0?``:e.atTime(d)].filter(e=>e!==``);return h.length>0&&p.push(h.join(` `)),u!==void 0&&u.length>0&&p.push(e.fix(u.map(t=>h8(e,t)))),p}var h8=(e,{path:t,value:n})=>n===void 0?e.remove(t):e.set(t,JSON.stringify(n));function g8(e,{file:t,failed:n}){let r=[];if(t!==null&&t.errors.length>0){r.push(e.layoutNotRead(t.file));for(let n of t.errors)r.push(...m8(e,t.file,n))}return n!==null&&r.push(n===`changed`?e.layoutChanged:e.notSaved(n.message)),r}function _8({orders:e},t){if(!Array.isArray(e))return null;let n=e=>function(e,t,n){let r=new Map;for(let i of e2(e,t)){let e=i.labels?.[n];e!==void 0&&r.set(e,i)}return r}(t,e,`order`),r=n(`order_on_time()`),i=n(`order_on_time_in_full()`),a=n(`order_lateness()`),o=n(`order_completion()`),s=n(`order_scrapped()`),c={late:[],open:[],on_time:[],not_due:[]};for(let{id:t,due:n}of e){let e=r.get(t)?.value,i=o.get(t)?.value??null,l=e===void 0?`not_due`:e===1?`on_time`:i===null?`open`:`late`,u=a.get(t);c[l].push({id:t,due:n,state:l,late:u?.value??null,complete:i,left:u?.accuracy.find(({kind:e})=>e===`censored`)?.units_inside??null,scrapped:s.get(t)?.value??0})}for(let e of[`late`,`open`])c[e].sort((e,t)=>t.late-e.late);let l=(e,n)=>{let r=t2(t,e);return r===null?null:{share:r,kept:[...n.values()].filter(({value:e})=>e===1).length}};return{by:c,due:r.size,onTime:l(`order_on_time()`,r),inFull:l(`order_on_time_in_full()`,i)}}var v8=1e-7,y8=({complete:e})=>e===null?null:e+v8;function b8(e,{state:t,late:n}){if(n===null)return``;if(t===`on_time`&&n===0)return e.orders.justOnTime;let r=ny(e,`s`,Math.abs(n),null);return t===`open`?e.orders.lateSoFar(r):t===`late`?e.orders.lateBy(r):e.orders.earlyBy(r)}var x8=e=>new Date(e*1e3).getUTCFullYear(),S8=({document:e})=>e.answer!==`cannot_tell_yet`,C8=({document:{stops:e}},t)=>t===void 0?e:e.filter(({station:e})=>e===t),w8=({begins:e,document:t},{from:n})=>e+(Date.parse(n)-Date.parse(t.from))/1e3,T8=({cost:e,if_waiting:t})=>Math.max(e?.value??0,t?.parts.value??0),E8=({document:{stops:e}},t)=>({place:t.number,leads:T8(t)>0&&e.every(e=>T8(e)<=T8(t))}),ex=(e,{value:t,upper:n})=>ny(e,`parts`,t,n===void 0||n<=t?null:n-t),tx=(e,{cost:t})=>t===void 0?e.stops.notTried:ex(e,t),nx=(e,t,{reason:n,from:r,lasts:i})=>`${n}, ${rx(e,t,r)}, ${ny(e,`s`,i,null)}`,rx=(e,{document:{day:t}},n)=>e.stops.at(n.startsWith(t)?n.slice(11,16):`${n.slice(0,10)} ${n.slice(11,16)}`),ix=(e,t,n)=>t.document.from_before.filter(({station:e})=>n===void 0||e===n).map(n=>e.stops.fromBefore(n.station,n.reason,rx(e,t,n.from))),ax=(e,{if_waiting:t})=>t===void 0?null:e.stops.ifWaiting(ex(e,t.parts),t.waited);function ox(e,{document:{day:t}}){let n=rv(Date.parse(`${t}T00:00:00Z`)/1e3);return e.stops.title(e.days(n,n))}function sx(e,{document:{counted:t,replayed:n}}){let r=t=>t===void 0?null:ny(e,`parts`,t,null);return e.stops.made(r(t.parts),r(n.parts))}function cx(e,{document:t}){let{answer:n,reason:r=``,missing:i,ordinary_days:a,usual_gap:o}=t,s=e.stops;if(i===void 0)return s.cannotTell[r]?.(a.days.length)??s.noAnswer;let c=ex(e,{value:Math.abs(i.value),upper:Math.abs(i.value)+lx(i)}),l=n===`missing`?s.missing(c):n===`more_than_explained`?s.more(c):s.explained(c,i.value<0);if(o===void 0)return l;let u=ny(e,`parts`,Math.abs(o.parts),null);return`${l} ${s.usually(u,o.parts<0)}`}var lx=({value:e,upper:t=e})=>t-e;function ux(e,{struck:t,together:n,waits:r}){let i=e.stops;return t.length===0?null:r?i.trying(t):n===void 0?i.notKnown(t):`${i.without(t,ex(e,n.parts))}${fx(e,n)}`}function dx(e,{document:{all_together:t}}){return t===void 0||t.stops.length<2?null:`${e.stops.all(ex(e,t.parts))}${fx(e,t)}`}function fx(e,{stops:t,parts:n,one_by_one:r}){if(r===void 0||t.length<2)return``;let[i,a]=[r,n.value].map(t=>ny(e,`parts`,t,null));return i===a?``:` ${r<n.value?e.stops.hid(i):e.stops.wonTwice(i)}`}var px=(e,{document:{replayed:t}},n)=>n.some(({cost:e})=>e!==void 0)?[e.stops.tooHigh(t.seeds.length)]:[],mx=({number:e},t)=>t?{out:[],back:[e]}:{out:[e],back:[]};async function hx(e){try{let{ok:t}=await fetch(`without`,{method:`PUT`,headers:{"content-type":`application/json`},body:JSON.stringify(e)});return t}catch(e){return console.warn(`taktsim view:`,e),!1}}var gx=[`calendar_time`,`running_time`,`cycles`],_x=24,vx=10,yx=100,bx=32,xx=8,Sx=20;function Q(e,t,...n){let r=document.createElement(e);return t!==``&&(r.className=t),r.append(...n),r}function Cx(e,t){e.textContent!==t&&(e.textContent=t)}var wx=class{node=Q(`div`,`rows`);#e;#t=Q(`div`,``);#n;constructor(e,t=``){this.#e=Q(`h2`,``,e),this.#n=t,this.node.append(this.#e,this.#t)}set(e){let t=e.length===0&&this.#n!==``?[[this.#n,``]]:e;for(this.node.hidden=t.length===0;this.#t.childElementCount>t.length;)this.#t.lastElementChild.remove();for(;this.#t.childElementCount<t.length;)this.#t.append(Q(`div`,`row`,Q(`span`,``),Q(`span`,``)));t.forEach(([e,t,n],r)=>{let i=this.#t.children[r];i.classList.toggle(`part`,n!==void 0),Cx(i.children[0],e),Cx(i.children[1],t)})}},Tx=class{#e;#t;#n;#r;#i;#a;#o;#s;#c=Q(`div`,`lists orders`);#l=null;folds;#u;constructor(e,t,n,r,{explained:i,fit:a,day:o},s=new Map){this.folds=s,this.#i=i,this.#a=a,this.#o=o,this.#e=e,this.#t=t,this.#n=n,this.#r=r,this.#s=this.#f(),this.#u=this.#s,this.#d()}show(e){let t=this.#t.model.parts[e];this.#u=t===void 0?this.#s:this.#k(t),this.#u!==this.#s&&this.#l!==null&&this.#u.tell(this.#l),this.#d()}#d(){let e=document.activeElement,t=e instanceof HTMLElement?e.dataset.stop:void 0;if(this.#e.replaceChildren(this.#u.node),e===null||t===void 0)return;let n=e=>this.#e.querySelector(`${e}[data-stop='${t}']`);(n(e.tagName)??n(`input`))?.focus()}update(e,t){this.#u.update(e,t)}#f(){let e=this.#n,{parts:t}=this.#t.model,n=this.#A(-1),r=Q(`b`,``),i=Q(`small`,``),a=Q(`b`,``),o=Q(`b`,``);this.#c.hidden=!0;let s=Q(`ul`,``),c=Q(`ul`,``),l=t.filter(e=>e.people>0),u=Q(`ul`,``),d=t.filter(e=>e.pieces>0),f=[...t.filter(w3),...l,...d],p=t.filter(e=>e.type===`Sink`),m=null,h=new Map,g=t=>{let n=ly(),r=Q(`span`,`share`),i=Q(`em`,``),a=Q(`button`,`station`,n,Q(`b`,``,t.id),r,i);a.addEventListener(`click`,()=>{this.#r.select(t.index)}),a.addEventListener(`dblclick`,()=>{this.#r.goTo(t.index)});let o=Q(`li`,``,a);h.set(o,()=>{if(m===null)return;let{tracks:o,time:s}=m,c=o.components[t.index],l=i8(e,t,o,s);l!==null&&(uy(n,l.sign),a.classList.toggle(`down`,l.sign===`down`),Cx(i,l.quiet?l.words:e.since(l.words,t8(e,l,s))),c.station!==null&&Cx(r,e.working(fv(S1(o,c,s).busy))))}),(t.people>0?c:t.pieces>0?u:s).append(o),v.observe(o)},_=new Set,v=new IntersectionObserver(e=>{for(let{target:t,isIntersecting:n}of e)n?(_.add(t),h.get(t)()):_.delete(t)},{root:this.#e,rootMargin:`400px`}),y=()=>{for(let e of f.slice(h.size,h.size+bx))g(e);h.size<f.length?setTimeout(y):C()},b=0,x=0,S=()=>{let e=[...h.values()];for(let t=0;t<xx&&x>0;t++,x--)e[b++%e.length]();x>0&&setTimeout(S,Sx)},C=()=>{x===0&&setTimeout(S,Sx),x=f.length};y();let w=Q(`div`,`lists results`);w.hidden=!0;let T=Q(`p`,`note`,e.noErrorBar);T.hidden=this.#o!==null;let E=Q(`div`,`big`,r,Q(`small`,``,this.#o===null?e.delivered:e.stops.delivered),i),D=Q(`div`,`two`,Q(`div`,``,a,e.onTheLine),Q(`div`,``,o,e.brokenDown));return{node:Q(`div`,`view`,...this.#v(),...this.#b(null),...this.#C(),E,D,this.#c,w,Q(`div`,``,Q(`h2`,``,e.stations),s),...l.length>0?[Q(`div`,``,Q(`h2`,``,e.people),c)]:[],...d.length>0?[Q(`div`,``,Q(`h2`,``,e.equipment),u)]:[],n.node,T),update:(s,c)=>{if(n.update(),E.hidden=D.hidden=f1(this.#t),s===null)return;let l=p.reduce((e,t)=>e+e0(s.components[t.index],c),0);Cx(r,String(l));let u=h1(l,this.#t,c);Cx(i,u===null?``:e.perHour(e.number(u,1)));let d=0,f=0;for(let e of t){let t=s.components[e.index];e.type!==`Sink`&&e.type!==`Source`&&(d+=E1(t,c)),t.station!==null&&t.station.state[_1(t.station,c)]===`down`&&f++}Cx(a,String(d)),Cx(o,String(f)),m={tracks:s,time:c};for(let e of _)h.get(e)();C()},tell:e=>{w.replaceChildren(...this.#m(e)),w.hidden=!1,T.hidden=!0}}}tellResults(e){this.#l=e,this.#s.tell(e),this.#u!==this.#s&&this.#u.tell(e)}tellOrders({by:e,due:t,onTime:n,inFull:r}){let i=this.#n.orders,a=new wx(i.title),o=[[i.onTime,n],[i.inFull,r]];a.set(o.flatMap(([e,n])=>n===null?[]:[[e,i.ofDue(n.kept,t,ny(this.#n,`share`,n.share,null))]])),a.node.hidden=!1,this.#c.replaceChildren(a.node,...t===0?[Q(`p`,``,i.noneDue)]:[],...n2.filter(t=>e[t].length>0).map(t=>{let n=i.states[t](e[t].length);return this.#_(t,n,t===`late`||t===`open`,e[t],e=>this.#p(e))}),Q(`p`,`note`,i.wholeRun)),this.#c.hidden=!1}#p(e){let t=y8(e),n=Q(t===null?`div`:`button`,`entry`,Q(`b`,``,e.id),Q(`span`,``,b8(this.#n,e)),Q(`em`,``,function(e,t,n){let r=e.orders,i=x8(w0(t,0)??0),[a=``,o]=n.due.split(`T`),s=Date.parse(`${a}T00:00:00Z`)/1e3,c=[r.due(`${iv(s,e,x8(s)!==i)}${o===void 0?``:`, ${o}`}`)],{complete:l,left:u,scrapped:d}=n;if(l!==null){let n=x8(w0(t,l)??0)!==i;c.push(r.complete(ov(l,t,e,n)))}else u!==null&&c.push(u===0?r.nothingLeft:r.left(u));return d>0&&u!==0&&c.push(r.scrapped(d)),c.join(` · `)}(this.#n,this.#t.model.local,e)));return t!==null&&n.addEventListener(`click`,()=>{this.#r.seek(t)}),n}#m(e){let t=this.#n,n=t.results,{model:r}=this.#t,i=new wx(n.title),a=[...e.leadTimes.values()];i.set(a.map(({sink:e,average:r})=>[a.length>1?n.timeTo(e):n.time,d2(t,`s`,r)])),i.node.hidden=!1;let o=this.#_(`oee`,n.stations,!0,[...e.oee.values()],e=>{let n=Q(`button`,`entry`,Q(`b`,``,e.station),Q(`span`,``,d2(t,`share`,e.oee)),Q(`em`,``,f2(t,e)));return n.addEventListener(`click`,()=>{this.#r.select(r.byId.get(e.station).index)}),n}),s=function(e,t,n){let r=({metric:e,labels:t={}})=>[e,...Object.entries(t).flatMap(([e,t])=>e===`resource`?[]:[t])].join(` `),i=n.map(n=>{let{metric:i,labels:a={}}=n,o=l2(i),{resource:s,state:c,factor:l,statistic:u,station:d,...f}=a,p=c===void 0?l===void 0?d===void 0?e.results.metrics[c2(i)]:e.results.stoppedBy(d):l===`oee`?`OEE`:e.results.factors[l]:g2(e,t.byId.get(o),c);if(p===void 0)return r(n);if(c2(i)===`stop_length`&&u===`max`)return[`${o}: ${e.results.longestStop}`,...Object.values(f)].join(`, `);let m=Object.values(f).map(t=>t===`(none)`?e.results.noKind:t),h=[_2(e,u),...m].filter(e=>e!==null);return[o===``?p:`${o}: ${p}`,...h].join(`, `)});return i.map((e,t)=>i.indexOf(e)===i.lastIndexOf(e)?e:r(n[t]))}(t,r,e.columns),c=[...e.shifts].map(([i,a])=>this.#_(`shifts of ${i}`,n.shifts(i),!0,a,n=>{let i=Q(`div`,`entry`,Q(`b`,``,n.shift),Q(`span`,``,v2(t,r,n)));return i.append(...s.map((r,i)=>Q(`div`,`row`,Q(`span`,``,r),Q(`span`,``,h2(t,e.columns[i],n.cells[i]))))),i}));return[i.node,...e.oee.size>0?[o]:[],...c,...this.#h(e)]}#h(e,t){return[x2(this.#n,e),...function(e,t,n){let r=e.results,i=e=>n===void 0?[...e.values()]:[e.get(n)].filter(e=>e!==void 0),a=i(t.leadTimes).filter(e=>e.inside>0),o=i(t.oee),s=o.filter(({ownAverage:e})=>e).map(({station:e})=>e),c=o.filter(e=>e.unjudged>0),l=t.leadTimes.size>1;return[...t.mayBeLonger?[r.mayBeLonger]:[],...a.map(e=>r.inside(e.inside,l?r.timeTo(e.sink):r.time)),...c.length===0?[]:[r.unjudged(b2(e,c.map(t=>`${t.station} (${(t=>ny(e,`items`,t,null))(t.unjudged)})`)))],...s.length===0?[]:[r.ownAverage(b2(e,s))],...n===void 0?t.unreported.map(({observable:t,reason:n})=>r.notReported(t,m2(e,n))):[]]}(this.#n,e,t)].map(e=>Q(`p`,`note`,e))}#g(e,t){let n=this.#n,r=n.results,i=[],a=t.oee.get(e.id),o=t.losses.get(e.id),s=t.leadTimes.get(e.id);if(a!==void 0||s!==void 0){let e=new wx(r.title);s!==void 0&&e.set([[r.time,d2(n,`s`,s.average)]]),a!==void 0&&e.set([[`OEE`,d2(n,`share`,a.oee)],...r2.map(e=>[r.factors[e],d2(n,`share`,a.factors[e]),`part`])]),i.push(e.node)}if(o!==void 0){let t=new wx(e.type===`Line`?r.lineStops:r.stops);t.set(o.flatMap(e=>[[e.name===`(none)`?r.noKind:e.name??r.all,d2(n,`share`,e.share)],...e.count===void 0?[]:[[r.count,d2(n,`stops`,e.count),`part`]],...e.average===void 0?[]:[[r.average,p2(n,e),`part`]]])),i.push(t.node)}return i.length===0?[]:[...i,...this.#h(t,e.id)]}#_(e,t,n,r,i){let a=this.folds.get(e)??{open:n,rows:vx};this.folds.set(e,a);let o=Q(`ul`,``),s=Q(`button`,``),c=()=>{for(let e of r.slice(o.childElementCount,a.rows))o.append(Q(`li`,``,i(e)));let e=r.length-o.childElementCount;s.hidden=e===0,s.textContent=this.#n.more(Math.min(e,yx))};s.addEventListener(`click`,()=>{let e=o.childElementCount;if(a.rows=e+yx,c(),!s.hidden)return;let t=o.children[e].firstElementChild;t.localName!==`button`&&(t.tabIndex=-1),t.focus()}),c();let l=Q(`details`,``,Q(`summary`,``,t),o,s);return l.open=a.open,l.addEventListener(`toggle`,()=>{a.open=l.open}),l}#v(){let e=this.#i;if(e===null)return[];let t=this.#n,{model:n}=this.#t,r=gy(e).map(({place:r,change:i})=>{let a=Q(`button`,`station`,vy(t,{place:r,leads:i.standing===`leading`}),Q(`b`,``,i.component),Q(`span`,`share`,by(t,e,i)),Q(`em`,``,Sy(t,n,i)));return a.addEventListener(`click`,()=>{let e=n.byId.get(i.component).index;this.#r.select(e),this.#r.goTo(e)}),Q(`li`,``,a)});return[Q(`div`,`first`,Q(`h2`,``,t.first.title),Q(`p`,`note`,wy(t,e)),Q(`ul`,``,...r),Q(`p`,``,function(e,t){let{answer:n,changes:r,replications:i}=t,a=e.first;return n===`one`?a.one:n===`several`?a.several(r.filter(({standing:e})=>e===`leading`).length):n===`none`?a.none:i===1?a.oneRun:gy(t).length>0?a.sameGain:a.notJudged}(t,e)),Q(`p`,`note`,t.first.step(e.replications)))]}#y(e){let t=this.#i,n=t?.changes.filter(({component:t})=>t===e.id)??[];if(t===null||n.length===0)return[];let r=this.#n,{model:i}=this.#t,a=new wx(r.first.triedHere);a.set(n.map(e=>[Sy(r,i,e),by(r,t,e)]));let o=_y(t).get(e.id);o!==void 0&&a.node.querySelector(`h2`).prepend(vy(r,o)),a.node.append(Q(`p`,`note`,wy(r,t)));let s=new wx(r.first.shows(t.replications));return s.set(function(e,t,n){let r=new Map;for(let{component:i,evidence:a}of n)for(let{metric:n,labels:o,unit:s,value:c,accuracy:l}of a){if(c===void 0)continue;let[a,u]=Cy(n),d=o.state??o.outcome??``,f=e.first.evidence,p=a===`state_shares`?Ty(e,t.byId.get(u),d):f[a]??f[d]??n,m=o.stop??``,h=`${u===i?``:`${u}: `}${p}${m===``?``:` (${m})`}`;r.set(JSON.stringify([n,o]),[h,ny(e,s,c,yy(l))])}return[...r.values()]}(r,i,n)),[a.node,s.node]}#b(e){let t=this.#a;if(t===null)return[];let n=this.#n,r=n.fit,i=Q(`h2`,``,r.title),a=e=>Q(`p`,`note`,...dy(e,r.verdicts.differs));if(t.other_line===!0)return[Q(`div`,`lists fit`,i,Q(`p`,``,r.otherLine))];let o=(t.parts??[]).map(t=>({one:t,checks:C2(t,e?.id)})),s=o.some(({checks:e})=>e.length>0),c=e===null?function(e,t){let{at_limit:n=[]}=t,r=u4(e,t);return n.length===0?r:`${r} ${e.fit.atLimit(b2(e,n),n.length)}`}(n,t):s?null:r.nothingHere(e.id),l=o.filter(({checks:e})=>e.length>0).map(({one:t,checks:r})=>{let i=`fit ${t.which}${e===null?``:` of one`}`;return this.#_(i,function(e,t,n){let r=n.filter(e=>S2(e)===`differs`).length,i=l4(e,t),a=`${e.fit.parts[t.which](t.periods,t.shifts)}${i===null?``:` (${i})`}`;return r===0?a:`${a}: ${e.fit.misses(r,n.length)}`}(n,t,r),t.which!==`fitted`,r,n=>e===null&&this.#t.model.byId.has(l2(n.metric))?this.#S(t,n):this.#x(t,n))});return[Q(`div`,`lists fit`,i,...c===null?[]:[Q(`p`,``,c)],...l,...function(e,t,n){let r=e.fit,{parts:i=[],doubts:a=0,made_with:o}=t,s=e=>n===void 0||e!==void 0&&l2(e)===n,c=i.flatMap(e=>e.checks).filter(({metric:e})=>s(e)),l=c.filter(({simulated:e})=>e.accuracy.some(({kind:e})=>e===`ideal_time_not_stated`)),u=[...new Set(l.map(({metric:e})=>l2(e)))],d=i.flatMap(({notes:e})=>e.filter(({metric:e})=>s(e)).map(({message:e})=>e)),f=i[0]?.runs??0;return[...c.length>0?[r.about(f)]:[],...n===void 0&&E2(t).size>0?[r.marked]:[],...n===void 0&&a>0?[r.doubts(a)]:[],...o===void 0?[]:[r.madeWith(o)],...u.length>0?[e.results.ownAverage(b2(e,u))]:[],...new Set(d)]}(n,t,e?.id).map(a))]}#x(e,t){let n=this.#n,r=n.fit,i=[[r.simulated,r4(n,t)],[r.measured,i4(n,t)],[r.gap,a4(n,t)],[r.allowed,o4(n,t)]];return Q(`div`,`entry`,Q(`b`,``,e4(n,this.#t.model,e,t)),vy(n,T2(t)),Q(`em`,``,t4(n,t)),...i.map(([e,t])=>Q(`div`,`row`,Q(`span`,``,e),Q(`span`,``,t))))}#S(e,t){let n=this.#n,{model:r}=this.#t,i=l2(t.metric),a=Q(`button`,`entry`,Q(`b`,``,`${i}: ${e4(n,r,e,t)}`),vy(n,T2(t)),Q(`em`,``,n.fit.both(r4(n,t),i4(n,t))),Q(`em`,``,t4(n,t)));return a.addEventListener(`click`,()=>{let{index:e}=r.byId.get(i);this.#r.select(e),this.#r.goTo(e)}),a}#C(){let e=this.#o;if(e===null)return[];let t=this.#n,n=t.stops,r=dx(t,e),i=ix(t,e),a=this.#E(),o=Q(`button`,``,n.putAllBack);o.dataset.stop=String(e.struck[0]),o.addEventListener(`click`,()=>{this.#D({out:[],back:e.struck},a)});let s=C8(e);return[Q(`div`,`lists costs`,Q(`h2`,``,ox(t,e)),Q(`p`,``,sx(t,e)),Q(`p`,``,cx(t,e)),...s.length+i.length===0?[Q(`p`,``,n.none)]:[],...i.map(e=>Q(`p`,``,e)),...S8(e)&&s.length>0?[Q(`p`,`note`,n.howTo)]:[],...this.#T(e),a,...e.struck.length>1?[o]:[],...s.length===0?[]:[this.#_(`stops of the day`,n.list(s.length,S8(e)),!0,s,t=>this.#O(e,t,a))],...r===null?[]:[Q(`p`,``,r)],...function(e,t){let n=e.stops,{stops:r,not_tried:i,still_drawn:a,unused_names:o,warnings:s}=t.document,c=e=>[...new Set(e)].join(`, `);return[...o.length>0?[n.unused(c(o.map(e=>`${e.entity}: ${e.signal}`)))]:[],...px(e,t,r),...S8(t)?i.flatMap(({reason:e,stops:t})=>n.whyNotTried[e]?.(t.length)??[]):[],...a.length>0?[n.stillDrawn(c(a.map(({station:e})=>e)))]:[],...s.map(({message:e})=>e)]}(t,e).map(e=>Q(`p`,`note`,e)))]}#w(e){let t=this.#o;if(t===null)return[];let n=this.#n,r=C8(t,e.id),i=ix(n,t,e.id);if(r.length+i.length===0)return[];let a=this.#E();return[Q(`div`,`lists costs`,Q(`h2`,``,ox(n,t)),...i.map(e=>Q(`p`,``,e)),...this.#T(t),a,Q(`ul`,``,...r.map(e=>Q(`li`,``,this.#O(t,e,a)))),...px(n,t,r).map(e=>Q(`p`,`note`,e)))]}#T(e){let t=ux(this.#n,e);return t===null?[]:[Q(`p`,`struck`,t)]}#E(){let e=Q(`p`,`struck`);return e.setAttribute(`role`,`alert`),e.hidden=!0,e}#D(e,t,n){t.hidden=!0,this.#r.strike(e).then(e=>{e||(n?.(),t.hidden=!1,t.textContent=this.#n.stops.refused)})}#O(e,t,n){let r=this.#n,i=this.#t.model.byId.get(t.station),a=ax(r,t),o=Q(`button`,`station`,vy(r,E8(e,t)),Q(`b`,``,t.station),...S8(e)?[Q(`span`,`share`,tx(r,t))]:[],Q(`em`,``,nx(r,e,t)),...a===null?[]:[Q(`em`,``,a)]);o.addEventListener(`click`,()=>{i!==void 0&&(this.#r.select(i.index),this.#r.goTo(i.index)),this.#r.seek(w8(e,t))});let s=e.struck.includes(t.number),c=Q(`div`,s?`stop out`:`stop`,o);if(S8(e)){let e=Q(`input`,``);e.type=`checkbox`,e.checked=!s,e.dataset.stop=String(t.number),e.setAttribute(`aria-label`,r.stops.has(t.number)),e.addEventListener(`change`,()=>{this.#D(mx(t,e.checked),n,()=>{e.checked=!s})}),c.prepend(Q(`label`,``,e))}return c}#k(e){let t=this.#n,{model:n}=this.#t,r=ly(),i=Q(`p`,`why`),a=Q(`div`,`big`),o=new wx(e.leaves===null?t.byArrival:t.nextToLeave,t.nothingInside);e.document.type===`Buffer`&&e.document.discipline===`priority`&&o.node.append(Q(`p`,`note`,t.byPriority));let s=e.type===`Assembly`&&e.makes>=0?n.materials[e.makes]:``,c=new wx(t.needs(s)),l=new wx(t.waitingInFront),u=Q(`div`,`shares`),d=e.line<0?t.station:{...t.station,...t.onLine},f=e.people>0,p=e.pieces>0,m=new Map,h=(e,t)=>{let n=Q(`i`,`bar ${e}`),r=Q(`span`,``),i=Q(`div`,`row`,Q(`span`,``,t),n,r);u.append(i),m.set(e,{row:i,bar:n,value:r})};if(f)for(let e of c1)h(e,t.peopleShare[e]);else if(p)for(let e of l1)h(e,t.pieceShare[e]);else for(let e of s1)h(e,d[e]);let g=new wx(f?t.people:t.peopleHere),_=n.parts.filter(e=>e.people>0),v=new wx(p?t.equipment:t.equipmentHere),y=p?[e]:n.parts.filter(e=>e.pieces>0),b=new wx(t.wantIt),x=new wx(t.fromTheModel);x.set(this.#V(e));let S=new wx(t.kindsOfStop);S.node.classList.add(`told`),S.set(this.#B(e));let C=Q(`button`,``,t.wholeLine);C.addEventListener(`click`,()=>{this.#r.wholeLine()});let w=Q(`div`,``,Q(`h2`,``,f?t.peopleShares:p?t.pieceShares:t.timeSoFar),u),T=Q(`div`,``),E=``,D=Q(`div`,`lists results`);D.hidden=!0;let O=Q(`p`,`note`,t.noErrorBar);O.hidden=this.#o!==null;let k=this.#A(e.index),A=Q(`div`,`head`,Q(`b`,``,r,e.id),C),j=Q(`div`,`view`,A,a,i,...this.#y(e),...this.#b(e),...this.#w(e),g.node,v.node,b.node,c.node,l.node,o.node,x.node,S.node,w,D,T,k.node,O),M=n.flows.filter(t=>t.to===e.index&&!t.rework&&C3(n.parts[t.from])).map(e=>n.parts[e.from]);return{node:j,update:(u,d)=>{if(k.update(),f1(this.#t))for(let e of[g,v,b,c,l,o,{node:w}])e.node.hidden=!0;if(u===null)return;let h=u.components[e.index],x=i8(t,e,u,d);if(uy(r,x?.sign??null),A.classList.toggle(`down`,x?.sign===`down`),a.hidden=!C3(e)&&e.type!==`Sink`&&e.type!==`Inspection`,C3(e)?Cx(a,t.unitsOf(E1(h,d),e.capacity)):e.type===`Sink`?Cx(a,`${String(e0(h,d))} ${t.delivered}`):e.type===`Inspection`&&Cx(a,`${String(t0(h,d))} ${t.scrapped}`),Cx(i,this.#M(e,u,h,d)),i.hidden=i.textContent===``,C3(e)){let t=[];T1(h,d,e=>t.push(e)),e.leaves===`last`&&t.reverse(),o.set(t.slice(0,20).map(e=>[this.#N(u,h.visits.unit[e]),sv(d-h.visits.arrived[e])]))}else o.set([]);o.node.hidden=!C3(e),c.set(s===``?[]:this.#P(u,h,e,d)),l.set(M.map(e=>[e.id,t.unitsOf(E1(u.components[e.index],d),e.capacity)])),g.set(f?this.#F(e,u,d):this.#I(e,_,u,d)),v.set(this.#L(e,y,u,d)),b.set(p?this.#R(((e,t,n,r,i)=>t.flatMap(t=>{let a=wb(r.components[t.index],i);return a?.reason!==`equipment`||!a.on.includes(n.index)?[]:[[t.id,t8(e,function(e,t,n,r){let{station:i,waits:a}=n.components[e.index],o=e=>e?.reason===`equipment`&&e.on.includes(t.index),s=i.since[_1(i,r)],c=g1(a.at,r);for(;c>0&&o(a.wait[c-1]);)c--;let l=Math.max(a.at[c],s);return{since:l,over:c===0&&l>s&&l<=n.from}}(t,n,r,i),i)]]}))(t,n.parts,e,u,d)):[]);let S=e.type===`Source`?[]:v0(h,d,8,this.#t.from),C=S.map(e=>String(e.time)).join();if(C!==E&&(E=C,this.#j(T,e,u,S)),w.hidden=h.station===null&&!f&&!p||e.type===`Source`,!w.hidden){let e=h.crew===null?h.gear===null?S1(u,h,d):a0(u,h.gear,d):i0(u,h.crew,d);for(let[t,{row:n,bar:r,value:i}]of m){let a=e[t]??0;n.hidden=a<=0,r.style.setProperty(`--share`,String(a)),Cx(i,fv(a))}}},tell:t=>{let n=this.#g(e,t);D.replaceChildren(...n),D.hidden=n.length===0,O.hidden=n.length>0}}}#A(e){let t=Q(`button`,``,e<0?this.#n.putAllBack:this.#n.putBack);t.addEventListener(`click`,()=>{this.#r.putBack(e)});let n=Q(`p`,`note`,this.#n.howToMove),r=()=>{t.hidden=!this.#r.moved(e),n.hidden=!this.#r.canMove(e)};return r(),{node:Q(`div`,`place`,n,t),update:r}}#j(e,t,n,r){let i=document.activeElement instanceof HTMLElement?document.activeElement.dataset.time:void 0;e.replaceChildren();let a=r.filter(({time:e})=>t.line<0||e>=n.from||wb(n.components[t.index],n.from)===null);if(a.length===0)return;e.append(Q(`h2`,``,this.#n.stopsAndWaits));let o=``;for(let{time:r}of a){let a=w0(this.#t.model.local,r),s=a===null?``:iv(a,this.#n);s!==o&&e.append(Q(`p`,`day`,s)),o=s;let c=i8(this.#n,t,n,Math.max(r,n.from)),l=Q(`button`,`happened`,Q(`time`,``,a===null?nv(r):av(a)),c?.brief??``);l.dataset.time=String(r),l.addEventListener(`click`,()=>{this.#r.seek(r)}),e.append(l),l.dataset.time===i&&l.focus()}}#M(e,t,n,r){let{parts:i}=this.#t.model,a=i8(this.#n,e,t,r)?.sign===`busy`?w1(n,r):-1;return a<0?function(e,t,n,r,i){let a=i8(e,n,r,i);if(a===null)return``;let{crew:o,gear:s}=r.components[n.index],c=o!==null||s!==null?a.words:e.since(a.words,t8(e,a,i)),l=`${c.charAt(0).toUpperCase()}${c.slice(1)}.`;if(function(e,t,n){let r=t.components[e.index];if(r.line===null||wb(r,n)?.reason!==`unit`)return!1;let i=t.components[e.stations[0]??-1];return i!==void 0&&wb(i,n)?.reason===`advance`}(n,r,i))return`${l} ${e.nextAdvance}`;let u=function(e,t,n,r){let i=wb(n.components[t.index],r),a=e=>e.stations.filter(e=>function(e,t,n){let r=e.components[t],{station:i}=r;return i!==null&&(i.state[_1(i,n)]===`down`||v1(r,n)>=0||v1(r,n)===-2)}(n,e,r));if(i===null)return a(t);if(i.reason===`people`){let e=i.on.filter(e=>a8(n.components[e],t.index,r)>0);return e.length>0?e:i.on}if(i.reason!==`advance`)return i.on.filter(e=>e!==t.line);let o=n.components[t.line],s=o.line,c=s.state[_1(s,r)],l=wb(o,r)?.on??a(e[t.line]);return c===`off`||c===`stopped`&&l.length===0?[t.line]:l.filter(e=>e!==t.index&&!(e=>wb(n.components[e],r)?.on.includes(t.index)===!0)(e))}(t,n,r,i);return[l,...u.slice(0,Eb).map(a=>function(e,t,n,r,i,a){let o=i.components[r.index];if(o.gear!==null)return function(e,t,n,r,i,a){let o=[...function(e,t,n){let r=s0(t,n).flatMap(({unit:e})=>e<0?[]:[e]),i=l0(e,new Set(r),n),a=new Map;for(let e of r){let t=i.get(e);t!==void 0&&a.set(t,(a.get(t)??0)+1)}return a}(i,r,a)].sort(([e,t],[n,r])=>r-t||e-n),s=o.slice(0,Eb).map(([n,r])=>e.piecesAt(r,t[n].id));return o.length>Eb&&s.push(`…`),e.gearDoes(n.id,c0(r,a),s.join(`, `))}(e,t,r,o.gear,i,a);if(o.crew!==null){let t=a8(o,n.index,a);return t>0?e.comes(r.id,t):e.groupDoes(r.id,r0(o.crew,a))}if(o.station!==null){let t=e8(r,i,a),n=r.stops[v1(o,a)];return n!==void 0&&t!==`unattended`?e.stationStops[n.planned===!0?`planned`:`breakdown`](r.id,n.stop):e.stationDoes[t](r.id)}return o.line===null?e.holds(r.id,E1(o,a),r.capacity):e.lineDoes[o.line.state[_1(o.line,a)]](r.id)}(e,t,n,t[a],r,i)),...u.length>Eb?[e.andMore(u.length-Eb)]:[]].join(` `)}(this.#n,i,e,t,r):this.#n.workingOn(this.#N(t,n.cycles.unit[a]),fv(C1(t,n,a,r)))}#N(e,t){let{names:n}=this.#t,{material:r,variant:i,orders:a}=e.units;return[n.material[r[t]-1]??this.#n.unit,this.#t.model.variants&&i[t]>0?this.#n.variant(n.variant[i[t]-1]??String(i[t])):``,a[t].length>0?this.#n.order(a[t].map(e=>n.order[e-1]??String(e)).join(`, `)):``].filter(e=>e!==``).join(`, `)}#P(e,t,n,r){let{materials:i,needs:a}=this.#t.model,o=new Map;return T1(t,r,n=>{let r=e.units.material[t.visits.unit[n]]-1;o.set(r,(o.get(r)??0)+1)}),(a[n.makes]??[]).map(e=>[i[e.material]??``,this.#n.has(o.get(e.material)??0,e.quantity)])}#F(e,t,n){let{parts:r}=this.#t.model,{crew:i}=t.components[e.index];if(i===null)return[];let a=n0(i,n).slice(0,_x).map(({state:e,station:t,task:i,since:a},o)=>{let s=r[t],c=this.#n.personDoes[e](s?.id??``,this.#z(s,i));return[String(o+1),this.#n.since(c,sv(n-a))]}),o=i.people.length-_x;return o>0?[...a,[``,this.#n.andMore(o)]]:a}#I(e,t,n,r){let i=t.flatMap(t=>n0(n.components[t.index].crew,r).flatMap(({state:n,station:i,task:a,since:o},s)=>{if(i!==e.index||n!==`busy`&&n!==`walking`)return[];let c=this.#n.here[n](this.#z(e,a));return[[`${t.id} ${String(s+1)}`,this.#n.since(c,sv(r-o))]]}));return this.#R(i)}#L(e,t,n,r){let{parts:i}=this.#t.model,a=t.map(e=>({gear:e,pieces:s0(n.components[e.index].gear,r)})),o=l0(n,new Set(a.flatMap(({pieces:e})=>e.flatMap(({unit:e})=>e<0?[]:[e]))),r),s=a.flatMap(({gear:t,pieces:n})=>n.flatMap(({state:n,unit:a,since:s},c)=>{let l=sv(r-s),u=o.get(a);if(t===e){let e=u===void 0?`…`:i[u].id;return[[String(c+1),this.#n.pieceDoes[n](e,l)]]}return u===e.index?[[`${t.id} ${String(c+1)}`,this.#n.pieceHere(l)]]:[]}));return this.#R(s)}#R(e){let t=e.length-_x;return t>0?[...e.slice(0,_x),[``,this.#n.andMore(t)]]:e}#z(e,t){return e===void 0?``:n8(this.#n,e,t)??``}#B(e){let t=this.#n;return e.stops.map(({stop:e,every:n,duration:r,planned:i=!1,by:a})=>{let o=gx.find(e=>e in n)??`cycles`,s=t.stopAfter[o](pv(n[o],t)),c=t.kindOfStop(i,s,pv(r,t));return a===void 0?[e,c]:[e,`${c}, ${(i?t.by:t.clearedBy)(hv(a,t))}`]})}#V(e){let t=mv(e.document,this.#n,C3(e)?[`capacity`]:[]);return e.takt>0&&t.unshift([this.#n.takt,sv(e.takt)]),t}},Ex=class{time=0;speed=60;playing=!1;held=!1;shown=null;problem=null;remark=null;left=null;movedOn=!1;#e=null;#t=``;#n=``;get newest(){return this.#e?.recording??this.shown}get stale(){return this.problem!==null&&!this.problem.ofRun&&this.shown!==null}begin(e,t,n){e===this.#t&&this.newest!==null?this.newest.again():(this.#t=e,this.start(t(),n))}start(e,t){this.#e={recording:e,since:t},this.#n=``,this.problem=null}finish(e){this.newest!==null&&(this.newest.complete=!0),this.#n=e.length===0?``:JSON.stringify(e)}report(e,t){this.problem=t.length===0?null:{file:e,errors:t,ofRun:JSON.stringify(t)===this.#n}}change(e){if(this.#e===null)return null;let{recording:t,since:n}=this.#e;return this.shown!==null&&t.end<this.time&&!t.complete&&e-n<400?null:(this.#e=null,this.shown=t,this.time=Math.max(this.time,t.from??0),this.remark=null,t)}advance(e){let t=this.shown;if(t!==null){if(f1(t))this.playing=!1,this.remark=`ends before day`;else if(this.time>t.end){if(!t.complete)return;this.time=t.end,this.playing=!1,this.remark=`ends before`}else this.playing&&!this.held&&(this.time=Math.min(t.end,this.time+e*this.speed),this.time<t.end||!t.complete||(this.playing=!1,this.remark=`ends`))}}play(e){e&&this.shown?.complete===!0&&this.time>=this.shown.end&&this.seek(0),this.playing=e,this.movedOn=!0}point(e){this.left??={time:this.time,playing:this.playing},this.movedOn=!1,e!==null&&(this.playing=!1,this.time=Math.max(this.shown?.from??0,e),this.remark=null)}back(){if(this.left===null)return;let{time:e,playing:t}=this.left;this.left=null,this.time=e,this.remark=null,this.playing=t}seek(e){this.shown!==null&&(this.time=Math.max(this.shown.from??0,Math.min(this.shown.end,e)),this.remark=null,this.movedOn=!0)}},e5=e=>JSON.stringify(Object.entries(e).sort(([e],[t])=>e<t?-1:1)),t5=class{positions=new Map;file=null;failed=null;#e;#t;#n=[];#r=null;#i=new Set;#a=``;#o=!1;#s=!1;constructor(e,t){this.#e=e,this.#t=t}get open(){return this.#e!==null&&this.file?.errors.length===0}heard(e){if(this.#r=e,this.open&&e.errors.length===0){if(e.version===this.file.version||e5(e.positions)===this.#a||this.#i.delete(e.version))return;if(this.#a===``&&e5(e.positions)===e5(Object.fromEntries(this.positions))){this.file=e,this.failed=null,this.#t();return}}this.#c(e),this.#t()}#c(e){this.#s=this.#a!==``,this.#o&&(this.failed=`changed`),this.#o=!1,this.#n=[],this.#i.clear(),this.file=e,e.errors.length===0&&(this.positions=new Map(Object.entries(e.positions)))}put(e,t){if(!this.open)return;this.#n=[...this.#n.slice(-49),this.positions];let n=new Map(this.positions);for(let r of e)t===null?n.delete(r):n.set(r,t);this.positions=n,this.#l()}undo(){let e=this.open?this.#n.pop():void 0;return e!==void 0&&(this.positions=e,this.#l(),!0)}async#l(){if(this.#a!==``)this.#o=!0;else do{this.#o=!1,this.#s=!1;let e=Object.fromEntries(this.positions);this.#a=e5(e);let t=await this.#e({positions:e,version:this.file.version});this.#u(e,t),this.#t()}while(this.#d())}#u(e,t){let n=this.#a;this.#a=``;let r=this.#r;if(this.#s){typeof t==`object`&&`version`in t||(this.failed=t);return}let i=r.version!==this.file.version,a=i&&e5(r.positions)===n?r.version:null,o=typeof t==`object`&&`version`in t?t.version:a;o===null?(t===`changed`&&i&&this.#c(r),this.failed=t,this.#o=!1):(this.file={...this.file,positions:e,version:o},this.failed=null,o!==r.version&&this.#i.add(o))}#d(){return this.#o}};async function n5(e){try{let t=await fetch(`layout`,{method:`PUT`,headers:{"content-type":`application/json`},body:JSON.stringify(e)});if(t.status===409)return`changed`;let n=await t.json();return t.ok&&n.version!==void 0?{version:n.version}:{message:n.message??`answer ${String(t.status)}`}}catch(e){return{message:e instanceof Error?e.message:String(e)}}}var r5=[2,1.5,1.25,1],i5=60,a5=8,o5=1500,s5=500,c5=3,l5=1.5,u5=.1,d5=.7,f5=.5,p5=2e4,m5=4,h5=18e4,g5=1.7,_5=.1,v5=35,y5=.9,b5=e=>[...e].sort((e,t)=>e-t)[Math.floor(e.length/2)]??0;function x5(e,t){let n=[Math.min(e,r5[0]),...r5.filter(t=>t<Math.min(e,r5[0]))],r=n.map(e=>({ratio:e,halo:!1}));return t?[{ratio:n[0],halo:!0},...r]:r}var S5=class{#e;#t=0;#n=[];#r=0;#i=0;#a=16.666666666666668;#o=0;#s=0;#c=p5;#l=!1;#u=0;#d=p5;constructor(e){this.#e=e}get step(){return this.#e[this.#t]}get best(){return this.#e[0]}offer(e){JSON.stringify(e)!==JSON.stringify(this.#e)&&(this.#e=e,this.#t=0,this.#c=p5,this.#u=0,this.#d=p5,this.#l=!1,this.rest())}rest(){this.#n=[],this.#r=0,this.#s=0}drawn(e){if(this.#i=e.passed>s5?this.#i+1:0,this.#i>0&&this.#i<c5)return!1;this.#n.push(e),this.#r+=e.passed;let t=this.#r<o5?i5:a5;if(this.#n.length<t)return!1;let n=this.#n,r=this.#r;this.#n=[],this.#r=0;let i=n.map(({passed:e})=>e),a=b5(i);this.#a=Math.min(this.#a,a),this.#u=Math.max(0,this.#u-r);let o=n.filter(e=>this.#f(e)).length/i.length>u5,s=n.flatMap(({chip:e})=>e===null?[]:[e]),c=b5(s)/this.#a;return(s.length>0?c>d5:o)?this.#m(i,a):o?(this.#s=0,this.#p(i,a),!1):(this.#s+=r,this.#h(c))}#f({passed:e,work:t=0}){let n=this.#a*l5;return e>n&&(t<this.#a||e-t>n)}#p(e,t){e.filter(e=>Math.abs(e-t)<t*_5).length>e.length*.9&&t<v5&&(this.#a=t)}#m(e,t){return this.#s=0,this.#u>0?!1:(this.#l&&(this.#c=Math.min(h5,this.#c*m5)),this.#l=!1,this.#t===0&&(this.#o=t),this.#t<this.#e.length-1?(this.#t++,!0):t<=this.#a*l5||t<this.#o*y5||(this.#u=this.#d,this.#d=Math.min(h5,this.#d*m5),this.#p(e,t),this.#t===0)?!1:(this.#t=0,!0))}#h(e){if(this.#s<this.#c||(this.#l=!1,this.#t===0))return!1;let[t,n]=[this.step,this.#e[this.#t-1]];return e*((n.ratio/t.ratio)**2*(n.halo&&!t.halo?g5:1))>f5?!1:(this.#s=0,this.#t--,this.#l=!0,!0)}},C5=class{beats={at:[],far:[],rate:[],lasts:[]};#e=0;#t;#n=[];#r=[];#i=1/0;#a;#o;#s=0;#c;constructor(e,t,n,r,{work:i,done:a}){this.#t=t,this.#a=e,this.#o=i.length>0?n:-1,this.#c=r;for(let e=0;e<i.length;e++)this.#l(e,i[e]-a[e]);this.#d()}state(e,t){this.#u(e),this.#t=t,this.#d()}start(e,t,n){this.#u(e),this.#l(t,this.#e+n),this.#o<=0&&(this.#o=0,this.#c=this.#i-this.#e),this.#d()}finish(e,t){this.#u(e);let n=this.#r.indexOf(t);this.#r.splice(n,1),this.#n.splice(n,1),this.#i=1/0;for(let e of this.#n)this.#i=Math.min(this.#i,e);this.#o=this.#n.length>0?0:-1,this.#c=this.#i-this.#e,this.#d()}#l(e,t){this.#n.push(t),this.#r.push(e),this.#i=Math.min(this.#i,t)}#u(e){let t=e-this.#a;t!==0&&(this.#a=e,this.#t&&(this.#e+=t),this.#o=Math.min(1,this.#o+this.#s*t))}#d(){let{at:e,far:t,rate:n,lasts:r}=this.beats,i=this.#i-this.#e;this.#s=this.#t&&this.#o>=0&&this.#o<1&&i>0?(1-this.#o)/i:0;let a=e.length-1;a>=0&&e[a]===this.#a?(t[a]=this.#o,n[a]=this.#s,r[a]=this.#c):(e.push(this.#a),t.push(this.#o),n.push(this.#s),r.push(this.#c))}},w5=7,T5=[1,2,8,4,3,0,6,10,5,9],E5=[5,3,5,3,2,3,2,3,3,5,6],e7=[1,2,3,4,5,8],t7=19,n7={state:0,since:1,working:2,about:3,delivered:4,scrapped:5,advance:6,times:7,units:8,far:9,lasts:10,unit:11,arrived:12,from:13,variant:14,material:15,order:16,hasCycle:17,cycle:18},r7=[n7.state,n7.about,n7.units,n7.unit],i7=1e9,a7=new Float64Array;function o7(e){let t=Number(e/1000000000n),n=Number(e%1000000000n);return e=>{let r=n+e,i=Math.floor(r/i7);return t+i+(r-i*i7)/i7}}var s7=e=>c7[e]??e-c7.length,c7=[-1,-2,-3,-4,-5,-6],l7=(e,t)=>e===`down`||e===`stopped`?t-1:e===`unattended`?s7(t):-1;function u7(e,t){let n=new DataView(e.buffer,e.byteOffset,e.byteLength),r=0,i=()=>(r+=4,n.getUint32(r-4,!0)),a=e=>Array.from({length:e},i),o=(t,n=!0)=>{let i=n?function(e,t,n){let r=0;for(let i=t;i<n;i++)e[i]<128&&r++;let i=new Float64Array(r),a=0,o=0,s=1;for(let r=t;r<n;r++){let t=e[r];t<128?(i[a++]=o+t*s,o=0,s=1):(o+=(t&127)*s,s*=128)}return i}(e,r,r+t):a7;return r+=t,i},s=i();r+=8;let c=n.getBigUint64(r,!0);r+=16,i(),i();let l=a(t7).map((e,n)=>o(e,t===void 0||r7.includes(n)));m7(p7(l[n7.unit]));let u=o7(BigInt((r+=8,n.getFloat64(r-8,!0))))(0);i();let d=i(),f=i(),p=m7(o(d));o(f,!1);let m=[a7,a7,a7,a7],h=E5.map((e,n)=>{n>=w5&&(m[n-w5]=o(i(),t===void 0&&n!==w5)),i();let r=t===void 0?n!==w5:t.includes(n),s=a(e).map(e=>o(e,r));return m7(s[0]),e7.includes(n)&&m7(p7(s[1])),n===9&&m7(s[3]),s}),[,g,_,v]=m;return{index:s,origin:c,start:o7(c)(0),end:u,full:l,orders:g,waits:_,people:v,eventTimes:p,tables:h}}var d7=64;function*f7(e,t){let n=E5.map(()=>0),r=T5.filter(t=>e.tables[t][0].length>0),i=o7(e.origin);for(let a=0;a<e.eventTimes.length;a++){a%d7===63&&(yield);let o=i(e.eventTimes[a]);for(let i of r){let r=e.tables[i],s=r[0];for(;n[i]<s.length&&s[n[i]]===a;)t(i,r,n[i]++,o)}}}function p7(e){for(let t=0;t<e.length;t++){let n=e[t];e[t]=n%2==1?-(n+1)/2:n/2}return e}function m7(e){for(let t=1;t<e.length;t++)e[t]+=e[t-1];return e}var h7=[`dark`,`lit`,`off`,`break`,`stopped`,`held`,`blocked`,`unattended`,`unequipped`,`setup`,`down`],g7=h7.indexOf(`lit`),_7=h7.indexOf(`down`),v7={idle:`dark`,starved:`dark`,waiting:`dark`,empty:`dark`,busy:`lit`,running:`lit`,working:`lit`,held:`held`,overrun:`held`,blocked:`blocked`,unattended:`unattended`,unequipped:`unequipped`,setup:`setup`,down:`down`,stopped:`stopped`,planned_stop:`stopped`,break:`break`,off:`off`},y7=[`down`,`setup`,`stopped`,`unattended`].map(e=>h7.indexOf(e)),b7=[`down`,`setup`,`blocked`,`unattended`,`unequipped`].map(e=>h7.indexOf(e)),x7=2048,S7=1e-9;function C7(e,t,n){if(e.fill!==null){let r=0;for(let i=t;i<n;i++)r=Math.max(r,e.fill[i]);return{look:`dark`,level:r/255}}let r=(n-t)*255,i=`dark`,a=0;for(let o=g7;o<h7.length;o++){let s=e.shares[o];if(s===void 0)continue;let c=0;for(let e=t;e<n;e++)c+=s[e];o===g7&&(a=c/r),(c*2>r||o===_7&&c>0)&&(i=h7[o])}return{look:i,level:a}}var w7=[-4,-5,-6],T7=class{till=0;from;courses;stops=[];lost;#e;#t;#n;#r;#i;#a;#o;constructor(e,t,n,r=0){let i=e.parts.length;this.from=r,this.#e=(n>r?n-r:1)/x7,this.courses=e.parts.map(e=>({shares:[],fill:e.type===`Buffer`?new Uint8Array(x7):null})),this.lost=new Float64Array(i),this.#t=e.parts.map((n,r)=>t[r].map(t=>h7.indexOf(t===`blocked`&&ev(e,n)?`held`:v7[t]))),this.#n=e.parts.map(e=>e.type===`Buffer`?e.capacity:0),this.#r=new Float64Array(i).fill(-1),this.#i=new Float64Array(i).fill(-1),this.#a=new Float64Array(i),this.#o=new Float64Array(i*h7.length)}add(e){let t=u7(e,[0,1]),{full:n}=t,r=new Map,i=0;this.#n.forEach((e,a)=>{let o=n[n7.units][a];if(e>0){for(let e=0;e<o;e++)r.set(n[n7.unit][i+e],a);this.#r[a]=o}else this.#s(a,n[n7.state][a],n[n7.about][a],t.start);i+=o}),function(e,t){for(let n=f7(e,t);n.next().done!==!0;);}(t,(e,t,n,i)=>{let a=t[1][n],o=t[2][n];if(e===0){this.#l(a,i),this.#s(a,o,t[4][n],i);return}let s=r.get(a);s!==void 0&&(this.#l(s,i),this.#r[s]--,r.delete(a)),this.#n[o]>0&&(this.#l(o,i),this.#r[o]++,r.set(a,o))});for(let e=0;e<this.#n.length;e++)this.#l(e,t.end),this.#d(e);this.till=t.end}#s(e,t,n,r){let i=this.#t[e][t]??-1,a=l7(h7[i],n);if(h7[i]===`unattended`&&a===-1||this.#r[e]===i&&this.#i[e]===a)return;let o=function(e,t,n,r){if(e===`unattended`&&n===`unattended`)return t===r;let[i,a,o]=e===`unattended`?[t,r,n]:[r,t,e];return e!==`unattended`&&n!==`unattended`?!1:i===-2?o===`down`&&a<0:i===-3?o===`setup`:i===a}(h7[this.#r[e]],this.#i[e],h7[i],a),s=(this.#r[e]!==i||a!==-1)&&!o;this.#r[e]=i,this.#i[e]=a,o||this.#c(e,r),r>=this.from&&s&&y7.includes(i)&&!w7.includes(a)&&this.stops.push({time:r,component:e})}#c(e,t){for(let n=this.stops.length-1;n>=0&&this.stops[n].time===t;n--)this.stops[n].component===e&&this.stops.splice(n,1)}#l(e,t){let n=this.#r[e],r=e*h7.length,i=this.#n[e]>0,a=Math.max(this.from,this.#a[e]);if(t<=this.from)this.#a[e]=t;else{for(n>=0&&!i&&b7.includes(n)&&(this.lost[e]+=t-a);;){let o=this.from+(this.#u(a)+1)*this.#e,s=t<o||this.#u(a)===2047;if(i?this.#o[r]=Math.max(this.#o[r],n):n>=0&&(this.#o[r+n]+=(s?t:o)-a),s)break;this.#a[e]=a=o,this.#d(e,this.#u(o)-1),this.#o.fill(0,r,r+h7.length)}this.#a[e]=t}}#u(e){return Math.min(2047,Math.max(0,Math.floor((e-this.from)/this.#e+S7)))}#d(e,t=this.#u(this.#a[e])){let{shares:n,fill:r}=this.courses[e],i=e*h7.length;if(r!==null){r[t]=Math.min(255,Math.ceil(this.#o[i]/this.#n[e]*255));return}let a=0;for(let e=0;e<h7.length;e++)a+=this.#o[i+e];if(!(a<=0))for(let e=g7;e<h7.length;e++){let r=this.#o[i+e]/a;if(r<=4*S7&&n[e]===void 0)continue;let o=+(e===_7&&r>4*S7);(n[e]??=new Uint8Array(x7))[t]=Math.max(o,Math.round(r*255))}}},E7=90,e9=9,t9=5,n9=30,r9=4,i9=1e-9,a9=class{run;seed;horizon;file;model;document;names;overview;from=0;#e=null;end=0;complete=!1;#t=[];#n=[];#r=0;#i=0;#a={tracks:null,fresh:null};#o={tracks:null,fresh:null};#s=0;#c;#l;#u;constructor(e){this.run=e.run,this.seed=e.seed,this.horizon=e.horizon,this.file=e.file,this.document=e.doc,this.model=function(e,t){let n=e.components??[],r=new Map((e.products??[]).map(e=>[e.id,e.bom])),i=new Map(t.map((e,t)=>[e,t])),a=t.map(e=>(r.get(e)??[]).map(e=>({material:i.get(e.material)??-1,quantity:b0(e.qty,1)}))),o=new Map(n.map((e,t)=>[e.id,t])),s=e=>o.get(e)??-1,c=new Map;for(let e of n)if(e.type===`Line`)for(let t of e.stations)c.set(t,s(e.id));let l=t=>{if(t.type!==`Buffer`||t.discipline===`priority`)return null;let i=0;for(let n of e.flow??[]){let e=Array.isArray(n);if((e?n.slice(0,-1):T0(n.from)).includes(t.id)&&(i++,!e&&Object.keys(n).some(e=>e!==`from`&&e!==`to`)))return null}if(i>1)return null;for(let[i,a]of E0(e)){if(i!==t.id)continue;let o=n[s(a)];if(e.control?.dispatch?.[a]!==void 0||o?.type===`Assembly`&&(r.get(o.produces)?.length??0)>1)return null}return t.discipline===`lifo`?`last`:`first`},u=n.map((e,t)=>{let n=e.type===`Source`?e.material:e.type===`Assembly`?e.produces:void 0;return{index:t,id:e.id,type:e.type,document:e,capacity:`capacity`in e?b0(e.capacity,1):1,line:c.get(e.id)??-1,stations:e.type===`Line`?e.stations.map(s):[],takt:e.type===`Line`&&e.takt!==void 0?x0(e.takt):0,makes:n===void 0?-1:i.get(n)??-1,stops:`stops`in e?e.stops??[]:[],people:e.type===`Operator`?e.people:0,pieces:e.type===`Equipment`?e.count:0,leaves:l(e)}}),d=[...E0(e)].map(([e,t])=>({from:s(e),to:s(t),rework:!1}));for(let e of u){let t=e.document.type===`Inspection`?e.document.rework_to:void 0;if(t===void 0)continue;let n=s(t),r=d.findIndex(t=>t.from===e.index&&t.to===n);r>=0&&d.splice(r,1),d.push({from:e.index,to:n,rework:!0})}return{name:e.model.name,local:function(e){let{start:t,offset_changes:n=[]}=e??{};if(t===void 0)return[];let r=S0(t);return[r,...n.map(S0)].map(({utc:e,offset:t})=>({from:e-r.utc,zero:r.utc+t}))}(e.experiment),parts:u,byId:new Map(u.map(e=>[e.id,e])),flows:d,materials:t.length>0?t:[``],shapes:t.length>0?function(e){let t=n=>1+e[n].reduce((e,n)=>Math.max(e,t(n.material)),0),n=e.map(()=>1);for(let t of e)for(let e of t)n[e.material]=Math.max(n[e.material],e.quantity);return e.map((e,r)=>e.length>0?Math.min(6,2+t(r)):n[r]>=4?0:n[r]>=2?1:2)}(a):[5],needs:t.length>0?a:[[]],variants:n.some(e=>e.type===`Source`&&e.variants!==void 0)}}(e.doc,e.materials),this.names={material:e.materials,variant:e.variants,order:e.orders},this.#l=e.states,this.#c=this.model.parts.map(e=>ev(this.model,e)),this.overview=new T7(this.model,e.states,e.horizon),this.#u=new Set(this.model.parts.keys())}showFrom(e){e!==this.from&&(this.from=e,this.overview=new T7(this.model,this.#l,this.horizon,e),this.#r=0)}#d(){if(this.from===0||this.#e!==null||this.end<this.from)return;this.#p(this.#o,this.from);let{from:e}=this,t=this.#o.tracks;t.begins=0,this.#e=t.components.map(n=>function(e,t,n){let{crew:r,gear:i}=t,a={...r===null?i===null?S1(e,t,n):a0(e,i,n):i0(e,r,n)},o=r?.people.length??i?.pieces.length??1;for(let e of Object.keys(a))a[e]*=n*o;return{delivered:e0(t,n),scrapped:t0(t,n),seconds:a}}(t,n,e)),this.#a={tracks:null,fresh:null},this.#o={tracks:null,fresh:null}}beatsOf(e){let t=[...e].some(e=>!this.#u.has(e));this.#u=e,t&&(this.#a={tracks:null,fresh:null},this.#o={tracks:null,fresh:null})}again(){this.#i=0}add(e){var t=new DataView(e.buffer,e.byteOffset,e.byteLength);let{index:n,start:r,end:i}={index:t.getUint32(0,!0),start:o7(t.getBigUint64(12,!0))(0),end:o7(BigInt(t.getFloat64(36+t.getUint32(32,!0),!0)))(0)},a=this.#n[this.#i];if(n!==this.#i||a!==void 0&&a!==r)throw Error(`block ${String(n)} came as number ${String(this.#i)}`);this.#i++,a===void 0&&(this.#t.push(e),this.#n.push(r),this.end=i)}survey(){let e=this.#t[this.#r];return e!==void 0&&(this.#r++,this.overview.add(e),!0)}at(e){return this.#t.length===0||e>this.end||f1(this)?null:(this.#d(),this.#f(e),this.#p(this.#a,e),this.#s=e,this.#a.tracks)}peek(e){return this.#t.length===0||e>this.end||f1(this)?null:(this.#d(),this.#g(this.#a,e)?this.#a.tracks:(this.#p(this.#o,e),this.#o.tracks))}moment(e){let t=this.#a;if(t.tracks===null||e>this.end)return e;this.#f(e);let n=performance.now();for(;;){let r=this.#g(t,e);if(r){this.#s=e,this.#h(t,e);let n=this.#n[t.tracks.last+1];if(n===void 0||g1(this.#n,e)<t.tracks.last)break;this.#_(t,n,e)}else this.#_(t,e);if(performance.now()-n>=(r?r9:n9))break}return this.#g(t,e)&&(this.#s=e),this.#s}#f(e){!this.#g(this.#a,e)&&this.#g(this.#o,e)&&(this.#a.tracks=this.#o.tracks,this.#a.fresh=null,this.#o.tracks=null)}#p(e,t){if(!this.#g(e,t))for(this.#h(e,t);!this.#g(e,t);)this.#_(e,t)}#m(e){let t=Math.max(0,g1(this.#n,e)),n=this.#u.size>0?E7:13;return{last:t,back:Math.max(0,t-t9,g1(this.#n,e-n))}}#h(e,t){let{last:n,back:r}=this.#m(t);e.fresh!==null&&(e.fresh.first>r||e.fresh.last<n)&&(e.fresh=null)}#g({tracks:e},t){let{last:n,back:r}=this.#m(t);return e!==null&&e.first<=r&&n<=e.last}#_(e,t,n=t){let{last:r}=this.#m(t),{back:i}=this.#m(n),{tracks:a}=e;if(a!==null&&a.first<=i&&r===a.last+1&&r-a.first<e9){a.more??=this.#b(a),a.more.next().done===!0&&(a.more=null);return}e.fresh??={steps:this.#v(i,r),first:i,last:r,time:n};let{done:o,value:s}=e.fresh.steps.next();if(o!==!0)return;let{time:c}=e.fresh;e.tracks=s,e===this.#a&&!this.#g(e,this.#s)&&(this.#s=c),e.fresh=null}*#v(e,t){let n=yield*this.#y(e);for(;n.last<t;)yield*this.#b(n);return n}*#y(e){let t=u7(this.#t[e]),{full:n}=t,r=o7(t.origin),{about:i,advance:a,arrived:o,cycle:s,delivered:c,far:l,from:u,hasCycle:d,lasts:f,material:p,order:m,scrapped:h,since:g,state:_,times:v,unit:y,units:b,variant:x,working:S}=o9(n),C={from:t.start,till:t.end,begins:this.from,first:e,last:e,components:[],units:{material:[],variant:[],orders:[]},passes:new Map(this.model.flows.map(e=>[d1(e.from,e.to),[]])),living:new Map,keepers:[],more:null};yield;let w=0,T=0,E=0,D=0,O=0,k=[];for(let[e,n]of this.model.parts.entries()){e%32==31&&(yield);let A=this.#l[e],j=r(-g[e]),M=S[e]>0,N=A[_[e]],ee=l7(N,i[e]),P=()=>({at:[j],state:[N],since:[j],stop:[ee],working:[M]}),te=y1(),F=n.type===`Operator`?{people:[],before:b1()}:null,ne=n.type===`Equipment`?{pieces:[],before:x1()}:null;A.forEach((t,r)=>{F===null?ne===null?n.type!==`Line`&&n.type!==`ShiftCalendar`&&(te[this.#S(e,t)]+=v[w+r]*i9):ne.before[t]=v[w+r]*i9:F.before[t]=v[w+r]*i9}),w+=A.length;let re=this.#e?.[e],ie=F?.before??ne?.before??te;for(let[e,t]of Object.entries(re?.seconds??{}))ie[e]-=t;let I=a[e],L={station:null,line:n.type===`Line`?P():null,calendar:n.type===`ShiftCalendar`?P():null,crew:F,gear:ne,before:te,waits:{at:[t.start],wait:[s9(t.waits,D)]},visits:{arrived:[],left:[],leftMax:[],unit:[],from:[],end:[]},cycles:{start:[],work:[],done:[],end:[],unit:[]},beats:null,deliveredBefore:c[e]-(re?.delivered??0),scrappedBefore:h[e]-(re?.scrapped??0),advances:I>0?[r(1-I)]:[]};D+=2+t.waits[D+1];for(let i=0;i<n.people;i++,O+=4){let[n,i,a,o]=t.people.subarray(O,O+4),s={at:[],state:[],station:[],task:[]};n>0&&l9(s,r(-i),this.#l[e][n-1],a,o),F?.people.push(s)}for(let i=0;i<n.pieces;i++,O+=4){let[n,i,a]=t.people.subarray(O,O+4),o={at:[],state:[],unit:[]};n>0&&k.push([o,r(-i),this.#l[e][n-1],a]),ne?.pieces.push(o)}let ae=F===null&&ne===null&&L.line===null&&L.calendar===null;N!==void 0&&ae&&(L.station={...P(),state:[this.#S(e,N)]}),C.components.push(L);for(let t=0;t<b[e];t++,T++){let t=C.units.material.length;C.units.material.push(p[T]),C.units.variant.push(x[T]);let n=m[T];C.units.orders.push(n>0?[n]:[]);let i={component:e,visit:L.visits.arrived.length,unit:t,cycle:-1};C.living.set(y[T],i),f9(L,r(-o[T]),t,u[T]-1),d[T]>0&&(i.cycle=L.cycles.start.length,p9(L,r(-s[E]),s[E+1]*i9,s[E+2]*i9,t),E+=3)}let{station:oe,cycles:se}=L,ce=oe===null||!this.#u.has(e)?null:new C5(t.start,M,l[e]*i9,f[e]*i9,se);C.keepers.push(ce),L.beats=ce?.beats??null}for(let[e,t,n,r]of k)u9(e,t,n,C.living,r);for(let e=0;e<t.orders.length;e+=2)C.units.orders[C.living.get(t.orders[e]).unit].push(t.orders[e+1]);return yield*this.#x(C,t),C}*#b(e){let t=u7(this.#t[e.last+1]);yield,yield*this.#x(e,t),e.last=t.index,e.till=t.end}*#x(e,t){let{components:n,units:r,living:i,keepers:a}=e,o=new Map,s=(e,t,r)=>{let i=n[e.component];i.visits.left[e.visit]=t,i.visits.end[e.visit]=r,o.set(i,Math.min(o.get(i)??1/0,e.visit)),e.cycle>=0&&i.cycles.end[e.cycle]===1/0&&(i.cycles.end[e.cycle]=t),e.cycle>=0&&a[e.component]?.finish(t,e.cycle),e.cycle=-1};yield*f7(t,(t,o,c,l)=>{let u=o[1][c];switch(t){case 0:{let e=n[u],t=this.#l[u][o[2][c]],r=e.station??e.line??e.calendar;if(r===null)break;let i=e.station===null?t:this.#S(u,t),s=r.state.length-1,d=l7(i,o[4][c]);r.since.push(r.state[s]===i&&r.stop[s]===d?r.since[s]:l),r.stop.push(d),r.at.push(l),r.state.push(i),r.working.push(o[3][c]>0),a[u]?.state(l,o[3][c]>0);break}case 1:{let t=o[2][c],a=i.get(u),d=-1;a===void 0?(a={component:t,visit:0,unit:r.material.length,cycle:-1},i.set(u,a),r.material.push(0),r.variant.push(0),r.orders.push([])):(d=a.component,s(a,l,`moved`),e.passes.get(d1(d,t))?.push(l)),a.component=t,a.visit=n[t].visits.arrived.length,f9(n[t],l,a.unit,d);break}case 2:{let{unit:e}=i.get(u);r.variant[e]=o[2][c],r.material[e]=o[3][c];let t=o[4][c];r.orders[e]=t>0?[t,...r.orders[e].slice(1)]:[];break}case 8:r.orders[i.get(u).unit].push(o[2][c]);break;case 9:{let{waits:e}=n[u];e.at.push(l);let t=c>0?o[3][c-1]:0;e.wait.push(c9(o[2][c],o[4].subarray(t,o[3][c])));break}case 3:{let e=i.get(u),t=n[e.component];e.cycle=t.cycles.start.length,p9(t,l,o[2][c]*i9,0,e.unit),a[e.component]?.start(l,e.cycle,o[2][c]*i9);break}case 4:{let e=i.get(u);e.cycle>=0&&(n[e.component].cycles.end[e.cycle]=l,a[e.component]?.finish(l,e.cycle)),e.cycle=-1;break}case 5:s(i.get(u),l,d9[o[2][c]]??`consumed`),i.delete(u);break;case 10:{let[,,e,t,r,a]=o,{crew:s,gear:d}=n[u],f=this.#l[u][t[c]-1];d===null?l9(s.people[e[c]],l,f,r[c],a[c]):u9(d.pieces[e[c]],l,f,i,r[c]);break}case 6:n[u].advances.push(l);break;default:throw Error(`table ${String(t)}`)}});for(let[{visits:e},t]of o){let n=t>0?e.leftMax[t-1]:-1/0;for(let r=t;r<e.left.length;r++)e.leftMax[r]=n=Math.max(n,e.left[r])}}#S(e,t){return t===`blocked`&&this.#c[e]?`held`:t}},o9=e=>Object.fromEntries(Object.entries(n7).map(([t,n])=>[t,e[n]]));function s9(e,t){return c9(e[t],e.subarray(t+2,t+2+e[t+1]))}function c9(e,t){if(e===0)return null;let n=u1[e-1];if(n===void 0)throw Error(`reason ${String(e)}`);return{reason:n,on:[...t]}}function l9(e,t,n,r,i){e.at.push(t),e.state.push(n),e.station.push(r-1),e.task.push(s7(i))}function u9(e,t,n,r,i){e.at.push(t),e.state.push(n),e.unit.push(r.get(i-1)?.unit??-1)}var d9=[`consumed`,`delivered`,`scrapped`];function f9({visits:e},t,n,r){e.arrived.push(t),e.left.push(1/0),e.leftMax.push(1/0),e.unit.push(n),e.from.push(r),e.end.push(null)}function p9({cycles:e},t,n,r,i){e.start.push(t),e.work.push(n),e.done.push(r),e.end.push(1/0),e.unit.push(i)}function m9(e,t){return{count:0,most:e,origins:new Float32Array(e*4),sizes:t?null:new Float32Array(e*3),edges:new Uint32Array(t?0:e),lights:new Uint32Array(e)}}var h9=(e,t,n)=>({mesh:e,batch:{...m9(t,!0),edges:new Uint32Array(t)},moments:n?{outs:[new Float32Array(t*4),new Float32Array(t*4)],glows:[new Uint8Array(t*4),new Uint8Array(t*4)],states:new Uint32Array(t)}:null}),g9=10,_9=(e,t=0,n=[])=>{let r=Math.max(9e3,Math.min(12e4,e*60));return{copies:n,standing:m9(t>0?r:0,!1),plates:m9(t*g9,!1),boxes:m9(r,!1),beams:m9(Math.max(64,e),!1),lamps:m9(Math.max(64,e),!0)}};function v9({batch:e},t,n,r,i,a,o){if(e.count>=e.most)return!1;let s=e.count++;return e.origins[s*4]=t,e.origins[s*4+1]=n,e.origins[s*4+2]=r,e.origins[s*4+3]=i,e.edges[s]=a,e.lights[s]=o,!0}function y9({batch:{count:e},moments:t},n,r,i){if(t!==null&&e!==0){for(let i=0;i<8;i++){let[a,o]=[i<4?0:1,(e-1)*4+i%4];t.outs[a][o]=n[i],t.glows[a][o]=Math.round(r[i]*255)}t.states[e-1]=i}}function b9(e,t,n,r,i,a){if(e.count>=e.most)return;let o=e.count++;e.origins[o*4]=t,e.origins[o*4+1]=n,e.origins[o*4+2]=r,e.origins[o*4+3]=i,e.lights[o]=a}var x9=.25,S9=.5,C9=4,w9=.95,T9=8,E9=9,eS=()=>new Float64Array(E9+8);function tS({motions:e},t){t.fill(0),e.forEach(({motion:e},n)=>{t[E9+n]=S4(e,0)})}var nS=class{#e=new Map;#t;constructor(e){this.#t=e}at(e,t,n,r,i){let a=t/(n*x9)+r,o=Math.floor(a),s=e=>(e-r)*n*x9,c=this.#e.get(e);return c===void 0&&(c={speed:0,step:0,over:this.#t(),next:this.#t()},this.#e.set(e,c)),c.speed!==n||c.step!==o&&c.step!==o-1?(i(s(o-1),c.over,null),i(s(o),c.next,c.over)):c.step===o-1&&([c.over,c.next]=[c.next,c.over],i(s(o),c.next,c.over)),c.speed=n,c.step=o,{kept:c,way:a-o}}},rS=class{#e=new nS(eS);at(e,t,n,{time:r,speed:i,calm:a},o,s){let{kept:c,way:l}=this.#e.at(e,r,i,0,(e,r)=>{(function(e,t,n,r,i,a,o){tS(t,o);let{beats:s,station:c}=e;if(s===null||c===null||n<0)return;let l=Math.max(n,a),{busy:u,even:d,often:f}=aS(e,c,l,r,a);o[T9]=d+iS(f)*((u?w9:0)-d);let p=Math.max(0,g1(s.at,l)),[m,h]=[Math.max(0,s.far[p]+s.rate[p]*(l-s.at[p])),s.rate[p]],g=s.far[p]<0?1/0:s.lasts[p]/r;t.motions.forEach(({motion:e,mean:t,rises:n,shines:a},s)=>{let c=i?0:iS(Math.min(f,h>0?g/Math.max(1,n):1/0)),l=0;if(c>0&&(u||a))for(let t=0;t<C9;t++){let n=m+h*r*x9*(.5+(t+.5)/C9);l+=S4(e,n>1?n%1:n)/C9}o[s]=d*t+c*((u?w9*l:0)-d*t),a&&(o[E9+s]=i?S4(e,0):t+c*(l-t))})})(t,n,e,i,a,o,r)});for(let e=0;e<s.length;e++)s[e]=c.over[e]+(c.next[e]-c.over[e])*l}},iS=e=>Math.max(0,Math.min(1,(e-S9)/.5));function aS({before:e},t,n,r,i){let a=Math.max(i,n-+r),o=_1(t,n),s=0,c=0;for(let e=o,r=n;e>=0&&r>a;e--){let n=e===0?a:Math.max(a,t.at[e]);t.state[e]===`busy`&&(s+=r-n,t.at[e]>a&&t.since[e]===t.at[e]&&c++),r=n}let l=n-a,u=Math.min(a,+r-l);return u>0&&(s+=u*e.busy/a),{busy:t.state[o]===`busy`,even:w9*Math.min(1,s/+r),often:c>0?+l/(c*(l+u)):1/0}}var oS=600,sS=2,cS=1.07,lS=1.7,uS=()=>({kind:1,tone:`ink`,strength:0,edge:0,work:0,steps:new Float64Array(8),down:null,lastDown:-1/0,rings:!1});function dS(e,t,n){let r=(e,t,r,i)=>{[n.kind,n.tone,n.strength,n.edge]=[e,t,r,i]};switch(e){case`busy`:case`idle`:case`starved`:r(1,`ink`,n.work*w9,n.work*w9);break;case`waiting`:r(1,`ink`,t?.35:0,t?.35:0);break;case`down`:r(4,`signal`,1,1);break;case`blocked`:t?r(1,`ink`,0,0):r(2,`muted`,.55,1);break;case`held`:r(1,`muted`,.55,1);break;case`unattended`:r(5,`ink`,.7,1);break;case`unequipped`:r(6,`ink`,.7,1);break;case`setup`:r(3,`muted`,.55,1);break;case`stopped`:r(3,`muted`,.22,0);break;case`off`:r(1,`ink`,0,0)}}function fS(e,t,n,r){let i=Math.max(r,t-+n),a=t-(n>=oS?2*x9:x9)*n,o=_1(e,t),s=new Map,c=0;for(let n=o,r=t;n>=0&&r>i;n--){let t=e.state[n];if(t===`down`&&r>a)return t;let o=n===0?i:Math.max(i,e.at[n]);s.set(t,(s.get(t)??0)+r-o),n>0&&e.at[n]>i&&e.state[n-1]!==t&&c++,r=o}let l=e.state[o];if(c>sS)for(let[e,t]of s)t>s.get(l)&&(l=e);return l}function pS({capacity:e},{cycles:{start:t,end:n}},r){let i=0;for(let a=g1(t,r),o=0;a>=0&&o<e*2;a--,o++)n[a]>r&&i++;return i/e*mS(e)}var mS=e=>e>1?Math.min(8,e):8,hS=class{#e=new nS(uS);at(e,t,n,{time:r,speed:i,calm:a},o,s=!0){let{kept:c,way:l}=this.#e.at(e.index,r,i,_S(e.index),(r,a,o)=>{(function(e,t,n,r,i,a,o){let{station:s}=n;if(s===null)return;let c=aS(n,s,r,i,t.from);a.work=(c.even+iS(c.often)*((c.busy?w9:0)-c.even))/w9;let l=fS(s,r,i,t.from);dS(l,e.type===`Source`,a);let u=o?.lastDown??-1/0;if(l===`down`){let e=s.since[_1(s,r)],t=r-e<2*x9*i;a.down=o?.down??(t?r:e),a.rings=o?.down==null?t&&r-u>lS*i:o.rings,a.lastDown=r}else[a.down,a.rings,a.lastDown]=[null,!1,u];(function(e,t,n,r,i,a,o){let{steps:s}=o;if(e.capacity>1){let t=pS(e,n,r);for(let e=0;e<8;e++)s[e]=+(e<t);return}let c=w1(n,r),l=c<0?0:C1(t,n,c,r),u=c>=0&&n.station.working[_1(n.station,r)]?n.cycles.work[c]/i:1/0,d=iS(Math.min(a.often,u));for(let e=0;e<8;e++){let t=e/8,n=a.even/w9*(1-t),r=+(l>t);if(d>0&&u<1/0){let e=e=>Math.floor(e)*(1-t)+Math.max(0,e%1-t),[n,i]=[l+.5*x9/u,l+1.5*x9/u];r=(e(i)-e(n))/(i-n)}s[e]=n+d*(r-n)}})(e,t,n,r,i,c,a)})(e,t,n,Math.max(r,t.from),i,a,o)}),{over:u,next:d}=c,f=u.kind===d.kind&&u.tone===d.tone?u:d;o.kind=d.kind,o.tone=d.tone,o.strength=f.strength+(d.strength-f.strength)*l,o.edge=f.edge+(d.edge-f.edge)*l;let p=u.down===null==(d.down===null)?u.work:d.work;o.work=p+(d.work-p)*l;for(let e=0;s&&e<8;e++){let t=u.steps[e];o.steps[e]=t+(d.steps[e]-t)*l}if(o.down=d.down,o.rings=d.rings&&(r-d.down)/i<lS,d.down===null||a)return;let m=gS((r-d.down)/i);o.strength*=m,o.edge*=.55+.45*m}},gS=e=>.72+.28*Math.cos(e/cS*2*Math.PI),_S=e=>e*.618%1,vS=400;function yS(e,t){let n=e=>Math.round(Math.max(0,Math.min(1,e))*255);return(n(e[0])|n(e[1])<<8|n(e[2])<<16|n(t)<<24)>>>0}function bS(e,t,n,r){let i=r=>Math.round((e[r]+(t[r]-e[r])*n)*255);return(i(0)|i(1)<<8|i(2)<<16|Math.round(r*255)<<24)>>>0}var xS=(e,t,n,r,i,a,o=!1)=>({x:e,y:t,z:n,width:r,height:i,depth:a,lamp:o}),SS=xS(0,0,0,2.4,.42,2.4),CS={Machine:[SS,xS(0,.42,0,1.7,.1,1.5,!0),xS(0,.42,-1.02,2.4,1.7,.34),xS(0,1.86,-.72,2.4,.26,.26)],Assembly:[SS,xS(0,.42,0,1.7,.1,1.5,!0),...[-1.08,1.08].flatMap(e=>[-1.08,1.08].map(t=>xS(e,.42,t,.2,1.75,.2))),xS(0,2.17,-1.08,2.36,.18,.2),xS(0,2.17,1.08,2.36,.18,.2),xS(-1.08,2.17,0,.2,.18,1.96),xS(1.08,2.17,0,.2,.18,1.96)],Split:[SS,xS(0,.42,0,1.7,.1,1.5,!0),xS(0,.42,-1.02,2.4,1.7,.34),xS(0,1.86,-.72,2.4,.26,.26),...[-.75,0,.75].map(e=>xS(1.32,0,e,.24,.3,.42))],Inspection:[SS,xS(0,.42,0,1.9,.1,1.3,!0),xS(0,.42,-1,.5,1.7,.3),xS(0,.42,1,.5,1.7,.3),xS(0,2.12,0,.5,.3,2.3)],Source:[xS(0,0,0,1.9,.22,1.9),xS(-.45,.22,0,1,.18,1.5,!0),xS(-.1,.22,-.85,.24,1.5,.24),xS(-.1,.22,.85,.24,1.5,.24),xS(-.1,1.72,0,.24,.24,1.94)],Sink:[xS(0,0,0,2.9,.12,2.6),xS(0,.12,0,2.7,.06,2.4,!0)],ShiftCalendar:[xS(0,0,0,1.7,.2,.7),xS(0,.2,0,1.6,1.6,.2)]},wS=[[.2,.2,.2],[.5,.1,.36],[.78,.14,.3],[.34,.05,.44],[.5,.3,.44],[.66,.26,.6],[.66,.26,.6]],TS=[.04,.04,.04],ES=32,eC={across:6,deep:5,layers:14},tC=eC.across*eC.deep,nC={height:.2,rim:.13,lamp:.03,low:.03,step:.14},rC=7,iC=4e3,aC=.1,oC=1/3,sC=4,cC=.1,lC=8,uC=4,dC=1,fC=class{#e;#t;#n;#r=uS();#i=new hS;#a=new nS(()=>({state:``,down:0}));#o=new Float64Array(3);#s=new Float64Array(3);#c;#l;#u;#d;#f=new Float64Array(8);#p=eS();#m=new rS;#h;#g=null;#_=[0,0];#v=[0,0];#y=1;#b=0;#x=0;#S=0;#C=0;#w=new Map;#T;constructor(e,t,n,r=n3){this.#e=e,this.#t=t,this.#n=n,this.#T=n.boxes,this.#c=new Float64Array(e.materials.length),this.#l=new Map(n.copies.map(e=>[e.mesh,e])),this.#u=e.materials.map(e=>r.unit(e));let i=t=>this.#u.map((n,r)=>function(e,t,n){if(t===null){let[t,n]=wS[e],r=n+.03;return t<.4?{along:4,across:2,pitchAlong:.38,pitchAcross:.34,layer:r,most:ES}:{along:2,across:2,pitchAlong:.8,pitchAcross:.38,layer:r,most:ES}}let[r,i]=n===`left`?[t.depth,t.width]:[t.width,t.depth],a=(e,t,n)=>Math.max(1,Math.min(n,Math.floor(e/(t+.06)))),[o,s]=[a(1.7,r,4),a(.8,i,2)],c=t.height+.03,l=Math.min(ES,o*s*Math.max(1,Math.floor(1.3/c)));return{along:o,across:s,pitchAlong:1.6/o,pitchAcross:.76/s,layer:c,most:l}}(e.shapes[r],n,t));this.#d={left:i(`left`),back:i(`back`)}}build(e,t){let{copies:n,standing:r,plates:i,boxes:a,beams:o,lamps:s}=this.#n;r.count=i.count=a.count=o.count=s.count=0;for(let{batch:e}of n)e.count=0;let{theme:c,camera:l,size:u,now:d,calm:f,speed:p}=t;this.#h=t,this.#g=e,this.#_=D(l.x,l.z),this.#v=[u.width/2/l.zoom,u.height/2/l.zoom],this.#y=f?1e-6:(e=>Math.min(13,Math.max(1.2,e*.32)))(p),this.#b=yS(c.line,.95),this.#x=yS(c.ink,0),this.#S=yS(c.ink,1),this.#C=yS(c.ground,.8),this.#K();for(let e of this.#t.paths)this.#D(e);for(let n of this.#e.parts){let i=this.#t.places[n.index],o=d-t.born[n.index],s=f?1:x4(o/800),c=Math.max(i.left,i.right,i.back,i.front)+3.5;if(s<=0||!this.#E(i.x,i.z,c))continue;let l=e?.components[n.index]??null;this.#T=r.most>0?r:a,n.type===`Line`?this.#V(n,i,l,s):C3(n)?this.#z(n,i,l,s):n.type===`ShiftCalendar`?this.#H(n,i,l,s):n.type===`Operator`||n.type===`Equipment`?this.#U(n,i,s):this.#A(n,i,l,s,o),this.#T=a,l!==null&&(f||o>900)&&n.type!==`Line`&&!T3(n)&&this.#q(n,i,l)}this.#W(),this.#G()}#E(e,t,n){let[r,i]=D(e,t);return Math.abs(r-this.#_[0])<this.#v[0]+n&&Math.abs(i-this.#_[1])<this.#v[1]+n+1.5}#D(e){let{now:t,time:n,speed:r,born:i,theme:a,calm:o}=this.#h;if(!o&&t-Math.max(i[e.from],i[e.to])<500)return;let s=this.#g?.passes.get(d1(e.from,e.to)),c=s===void 0?-1:g1(s,n),l=Math.max(1.6,r*.16);for(let[t,r,i]of e.steps){if(!this.#E(t,r,1))continue;let e=0;for(let t=c,r=0;t>=0&&r<16;t--,r++){let r=n-s[t]-i*this.#y*.8;if(r>l*4)break;r>=0&&(e+=Math.exp(-r/l))}this.#O(t,0,r,.3,.05,.3,this.#b,yS(a.ink,e),1)}}#O(e,t,n,r,i,a,o,s,c,l=this.#T){(function(e,t,n,r,i,a,o,s,c,l){if(e.count>=e.most||a<=0||e.sizes===null)return;let u=e.count++;e.origins[u*4]=t,e.origins[u*4+1]=n,e.origins[u*4+2]=r,e.origins[u*4+3]=l,e.sizes[u*3]=i,e.sizes[u*3+1]=a,e.sizes[u*3+2]=o,e.edges[u]=s,e.lights[u]=c})(l,e,t,n,r,i,a,o,s,c)}#k(e,t){t===null?Object.assign(this.#r,uS()):this.#h.paused?function(e,t,n,r,i){let a=n.station,o=a?.state[_1(a,r)]??`off`;i.work=+(o===`busy`),i.down=null,i.rings=!1,dS(o,e.type===`Source`,i),o===`down`&&(i.down=r);let s=e.capacity>1||a===null?-1:w1(n,r),c=e.capacity>1?pS(e,n,r):s<0?0:C1(t,n,s,r)*8;for(let e=0;e<8;e++)i.steps[e]=+(e<c)}(e,this.#g,t,this.#h.time,this.#r):this.#i.at(e,this.#g,t,this.#h,this.#r,this.#h.camera.zoom>lC)}#A(e,t,n,r,i){let{theme:a,time:o,calm:s,paused:c,speed:l,camera:u}=this.#h,d=a.name===`dark`,{x:f,z:p}=t;this.#k(e,n);let m=this.#r,h=a[m.tone];if(n!==null&&n.station!==null&&!this.#P()){let e=s?1:x4((i-300)/900);if(m.down!==null){let t=(o-m.down)/l,n=m.rings&&!s?.8+t*9:0,r=s||c?.6:.55+.15*((gS(t)-.72)/.28);b9(this.#n.lamps,f,p,9,n,yS(a.signal,r*e))}else m.work>.01&&b9(this.#n.lamps,f,p,7,0,yS(a.ink,m.work*.42*e))}let g=bS(a.line,h,m.edge,.9),_=yS(h,m.strength),v=n===null?-1:w1(n,o),y=n===null?-1:this.#j(t,n,v);if(t.shape!==null){this.#N(e,t.shape,n),this.#M(t.shape,n,y);let i=this.#l.get(t.shape.mesh);v9(i,f,0,p,r,g,yS(a.ink,this.#p[T9]))&&y9(i,this.#f,this.#p,_);let{dx:o,dz:s,width:c,depth:l}=t.plate,{plates:u}=this.#n,[d,h]=[nC.height*r,2*nC.rim];this.#O(f+o,0,p+s,c,d,l,g,this.#x,1,u),this.#O(f+o,d,p+s,c-h,nC.lamp*r,l-h,g,_,m.kind,u)}else for(let n of CS[e.type]){let[e,i,a,o]=t.turned?[n.z,n.x,n.depth,n.width]:[n.x,n.z,n.width,n.depth];this.#O(f+e,n.y*r,p+i,a,n.height*r,o,g,n.lamp?_:this.#x,m.kind)}for(let e of t.trays){let[t,n]=e.side===`left`?[.8,1.7]:[1.7,.8];this.#O(f+e.dx,0,p+e.dz,t,.5*r,n,this.#b,this.#x,1)}if(r<1)return;let b=yS(a.ink,m.work*.9),x=m.work>.01,S=v<0||c?1/0:n.cycles.work[v]/e.capacity/l,C=S<oC?0:y;if(t.shape===null){if(e.type===`Machine`||e.type===`Split`){let e=C<0?-.8:-.8+1.6*C;if(this.#O(f+e,1.35,p-.35,.46,.5,.9,g,b,11),x&&d){let t=yS(a.ink,m.work*.75);this.#O(f+e,.55,p,.07,.85,.5,0,t,11,this.#n.beams)}}else if(e.type===`Assembly`){let e=Math.min(uC,Math.floor(S/dC)),t=C<0?1.5:1.5-.62*Math.abs(Math.sin(C*Math.PI*e));this.#O(f,t,p,.8,.3,.8,g,b,11),this.#O(f,t+.3,p,.12,1.87-t,.12,g,this.#x,1)}else if(e.type===`Inspection`&&x&&C>=0&&d){let e=yS(a.ink,m.work*.34);this.#O(f-.75+1.5*C,.5,p,.05,1.6,1.7,0,e,11,this.#n.beams)}}e.type===`Sink`?this.#I(t,n):e.type!==`Source`&&u.zoom>lC&&this.#F(e,t),e.document.type===`Inspection`&&e.document.scrap_rate!==void 0&&this.#R(t,n)}#j({shape:e},t,n){let{time:r}=this.#h,{beats:i}=t;if(e!==null&&i!==null){let e=Math.max(0,g1(i.at,r));return Math.min(1,i.far[e]+i.rate[e]*(r-i.at[e]))}return n<0?-1:C1(this.#g,t,n,r)}#M({motions:e},t,n){let{calm:r,paused:i,speed:a,time:o}=this.#h,s=t?.beats??null,c=s===null?0:s.lasts[Math.max(0,g1(s.at,o))],l=n<0||r||!i&&c<aC*a;e.forEach(({motion:e,shines:t},r)=>{this.#f[r]=t?this.#p[E9+r]:S4(e,l?0:n)})}#N(e,t,n){let{calm:r,paused:i,time:a}=this.#h;n===null?tS(t,this.#p):i?function(e,t,n,r,i){tS(t,i);let{beats:a,station:o}=e;if(a===null||o===null)return;let s=Math.max(0,g1(a.at,n)),c=o.state[_1(o,n)]===`busy`?w9:0;i[T9]=c;let l=Math.max(0,Math.min(1,a.far[s]+a.rate[s]*(n-a.at[s])));t.motions.forEach(({motion:e,mean:t},n)=>{i[n]=c*(r?t:S4(e,l)),i[E9+n]=S4(e,r?0:l)})}(n,t,a,r,this.#p):this.#m.at(e.index,n,t,this.#h,this.#g.from,this.#p)}#P(){return this.#h.camera.zoom<2}#F(e,t){let n=mS(e.capacity),r=2/(n>1?n-1:1),i=Math.min(.5,r*.7),{plate:a}=t;for(let e=0;e<n;e++){let o=n>1?e*r-1:0,s=this.#r.steps[e],c=s===0?this.#x:s===1?this.#S:yS(this.#h.theme.ink,s);if(a!==null){let[e,n,r,s]=t.turned?[a.dx+a.width/2,a.dz-o,.05,i]:[a.dx+o,a.dz+a.depth/2,i,.05],{plates:l}=this.#n;this.#O(t.x+e,nC.low,t.z+n,r,nC.step,s,this.#b,c,11,l)}else this.#O(t.x+o,.13,t.z+1.2,i,.2,.05,this.#b,c,11)}}#I(e,t){if(t===null)return;let{theme:n,time:r}=this.#h,i=Math.min(e0(t,r-this.#y),tC*eC.layers),a=Math.max(0,Math.floor(i/tC)-1);for(let t=0;t<a;t++)this.#O(e.x,.18+t*.2,e.z,2.46,.18,2.04,this.#C,yS(n.ink,.8),11);for(let t=a*tC;t<i;t++){let r=t%tC,i=.18+Math.floor(t/tC)*.2,a=e.x-1.05+r%eC.across*.42,o=e.z-.84+Math.floor(r/eC.across)*.42;this.#O(a,i,o,.36,.18,.36,this.#C,yS(n.ink,.95-.0625*(t*7%5)),11)}}#L({x:e,z:t,shape:n}){return n===null?[e,t-3.1]:[e+n.width/2-.65,t-n.depth/2-1.85]}#R(e,t){let{theme:n,time:r}=this.#h,[i,a]=this.#L(e);if(this.#O(i,0,a,1.3,.1,1.3,this.#b,this.#x,1),t===null)return;let o=Math.min(54,t0(t,r-this.#y));for(let e=0;e<o;e++){let t=i-.4+e%3*.4,r=a-.4+Math.floor(e/3)%3*.4;this.#O(t,.1+Math.floor(e/9)*.24,r,.3,.22,.3,yS(n.muted,1),yS(n.muted,.5),2)}}#z(e,t,n,r){let i=E3(e),a=t.turned?t.front:t.right;if(e.capacity<=20){for(let e=0;e<i;e++){let n=(e-(i-1)/2)*S3,[a,o]=t.turned?[0,n]:[n,0];this.#O(t.x+a,0,t.z+o,.66,.08*r,.66,this.#b,this.#x,1)}return}let[o,s]=t.turned?[.66,a*2]:[a*2,.66];if(this.#O(t.x,0,t.z,o,.08*r,s,this.#b,this.#x,1),n===null||r<1)return;let c=a*2*Math.min(1,E1(n,this.#h.time)/e.capacity),l=a-c/2,[u,d,f,p]=t.turned?[0,l,.5,c]:[l,0,c,.5];c>0&&this.#O(t.x+u,.08,t.z+d,f,.24,p,this.#C,this.#S,11)}#B(e,t,n){let{time:r,speed:i,paused:a}=this.#h;if(t===null)return{state:n,down:r};if(a)return{state:t.state[_1(t,r)],down:r};let{from:o}=this.#g,{next:s}=this.#a.at(e.index,r,i,_S(e.index),(e,n,r)=>{let a=Math.max(e,o);n.state=fS(t,a,i,o),n.down=r?.state===`down`?r.down:a}).kept;return{state:s.state,down:s.down}}#V(e,t,n,r){let{theme:i,time:a,speed:o,paused:s,calm:c}=this.#h,l=n?.line??null,{state:u,down:d}=this.#B(e,l,`empty`),f=c||s?1:gS((a-d)/o),p=pC[u],m=u===`down`?i.signal:u===`running`?i.ink:i.muted,h=p.strength*(u===`down`?f:1),g=yS(m,h*r),_=bS(i.line,m,h,.95),v=.14*r,y=t.left+t.right,b=t.back+t.front;this.#O(t.x,0,t.z-t.back,y,v,.16,_,g,p.kind),this.#O(t.x-t.left,0,t.z,.16,v,b-.16,_,g,p.kind),this.#O(t.x+t.right,0,t.z,.16,v,b-.16,_,g,p.kind);let x=n===null?-1:g1(n.advances,a),S=x<0||e.takt===0?0:Math.min(1,(a-n.advances[x])/e.takt),C=!s&&e.takt<oC*o,w=Math.max(1,Math.round(y/.56)),T=y/w,[E,D]=u===`down`?[i.signal,f]:[i.ink,.92];for(let n=0;n<w;n++){let r=(n+.5)/w,i=e.takt===0||u===`empty`?0:C?1-r:+(r<=S),a=t.x-t.left+(n+.5)*T;this.#O(a,0,t.z+t.front,T*.78,v*1.3,.4,this.#b,i>0?yS(E,i*D):this.#x,11)}}#H(e,t,n,r){let{theme:i,time:a}=this.#h,o=n?.calendar??null,{state:s}=this.#B(e,o,`off`),c=mC[s],l=yS(s===`working`?i.ink:i.muted,c.strength),u=bS(i.line,i.ink,c.strength,.9);for(let e of CS.ShiftCalendar)this.#O(t.x+e.x,e.y*r,t.z+e.z,e.width,e.height*r,e.depth,u,this.#x,1);if(r<1)return;let d=t.z+.14;for(let e=0;e<12;e++){let n=e/12*Math.PI*2,[r,i]=[Math.sin(n)*.6,Math.cos(n)*.6];this.#O(t.x+r,.95+i,d,.12,.12,.06,this.#x,l,c.kind)}let f=a/3600%12/12;for(let e=0;e<4;e++){let n=e*.11,[r,i]=[Math.sin(f*Math.PI*2)*n,Math.cos(f*Math.PI*2)*n];this.#O(t.x+r,.95+i,d,.1,.1,.08,this.#x,l,c.kind)}}#U(e,t,n){let{x:r,z:i,left:a,front:o}=t,s=e.people+e.pieces;this.#O(r,0,i,2*a,.06*n,2*o,this.#b,this.#x,1);for(let e=0;e<Math.min(s,24);e++){let[r,i]=_4(t,e,s);this.#O(r,.06*n,i,.46,.03,.46,this.#b,this.#x,1)}}#W(){if(this.#g===null)return;let{time:e,calm:t,camera:n,theme:r}=this.#h;if(n.zoom<sC)return;let i=yS(r.ink,.92),a=new Map;for(let n of this.#e.parts){let{crew:r}=this.#g.components[n.index];if(r===null)continue;let{places:o}=this.#t;y4(r,o[n.index],o,{time:e,glide:this.#y,calm:t},a,(e,t)=>{this.#E(e,t,1)&&(this.#O(e,.09,t,.32,.56,.24,this.#C,i,11),this.#O(e,.69,t,.2,.2,.2,this.#C,i,11))})}}#G(){if(this.#g===null||this.#h.camera.zoom<sC)return;let{time:e,theme:t}=this.#h;for(let n of this.#e.parts){let{gear:r}=this.#g.components[n.index];if(r===null)continue;let i=this.#t.places[n.index];s0(r,e).slice(0,24).forEach(({state:e},r)=>{if(e===`held`)return;let[a,o]=_4(i,r,n.pieces),[s,c]=e===`free`?[.92,11]:[.55,12];this.#E(a,o,1)&&this.#O(a,.09,o,.42,cC,.42,this.#C,yS(t.ink,s),c)})}}#K(){this.#w.clear();for(let{gear:e}of this.#g?.components??[])if(e!==null)for(let{unit:t}of s0(e,this.#h.time))t>=0&&this.#w.set(t,(this.#w.get(t)??0)+1)}#q(e,t,n){let{time:r,calm:i}=this.#h,{visits:a}=n,o=this.#y,s=this.#c.fill(0),c=C3(e),l=c&&e.capacity>20,u=this.#o,d=0,f=g1(a.arrived,r),p=g1(a.leftMax,r-o)+1,m=e.leaves===`last`;for(let h=p;h<=f;h++){let g=m?p+f-h:h,_=a.unit[g],v=Math.max(0,this.#g.units.material[_]-1),y=a.left[g],b=y<=r,x=r-a.arrived[g],S=b?x4((r-y)/o):0;if(c){if(b){d+=1-S;continue}if(l&&x>=o)continue;this.#J(e,t,l?0:d,u),d+=m&&x<o&&!i?x4(x/o):1}else if(t.trayOf.has(v)&&v!==e.makes){let n=s[v];s[v]=n+1-S;let i=Math.max(1,this.#e.needs[e.makes].find(e=>e.material===v).quantity/this.#d[t.trayOf.get(v).side][v].most),a=Math.floor(n/i);if(n>0&&Math.floor((n-1)/i)===a)continue;if(this.#Y(t,v,a,u),b){let e=x4((r-y)/(o*.85));if(e>=1)continue;let[n,i,a]=t.shape?.work??[0,0,.55];u[0]+=(t.x+n-u[0])*e,u[1]+=(t.z+i-u[1])*e,u[2]+=(a-u[2])*e+Math.sin(e*Math.PI)*.4,this.#$(_,v,u);continue}}else if(b){if(h<f-vS)continue;if(a.end[g]===`scrapped`&&S<1){let[e,n]=this.#L(t);this.#X(t,u),u[0]+=(e-u[0])*S,u[1]+=(n-u[1])*S,this.#$(_,v,u)}if(e.type!==`Sink`||x>=o)continue;this.#Z(e,t,n,u)}else this.#Z(e,t,n,u);let C=a.from[g];if(C<0){if(e.type===`Assembly`&&x<o*.7)continue}else if(x<o&&!i){let t=this.#t.pathOf.get(C*this.#e.parts.length+e.index);t!==void 0&&(this.#Q(C),hC(t,this.#s,u,x4(x/o)))}this.#$(_,v,u)}}#J(e,t,n,r){let i=((E3(e)-1)/2-Math.min(n,E3(e)-1))*S3;r[0]=t.x+(t.turned?0:i),r[1]=t.z+(t.turned?i:0),r[2]=.1}#Y(e,t,n,r){let i=e.trayOf.get(t),{along:a,across:o,pitchAlong:s,pitchAcross:c,layer:l}=this.#d[i.side][t],u=(n%a-(a-1)/2)*s,d=(Math.floor(n/a)%o-(o-1)/2)*c,[f,p]=i.side===`left`?[d,u]:[u,d];r[0]=e.x+i.dx+f,r[1]=e.z+i.dz+p,r[2]=.5+Math.floor(n/(a*o))*l}#X(e,t){let[n,r,i]=e.shape?.work??[0,0,.53];t[0]=e.x+n,t[1]=e.z+r,t[2]=i}#Z(e,t,n,r){if(this.#X(t,r),e.type!==`Source`&&e.type!==`Sink`)return;let i=e.type===`Source`?.2:0;if(r[0]=t.x+(t.turned?0:i),r[1]=t.z+(t.turned?i:0),e.type===`Sink`){let e=Math.floor(e0(n,this.#h.time-this.#y)/tC);r[2]=.3+Math.min(eC.layers,e)*.2}else r[2]=.4}#Q(e){let t=this.#e.parts[e],n=this.#t.places[e];C3(t)?this.#J(t,n,0,this.#s):this.#X(n,this.#s)}#$(e,t,n){let r=n[0],i=n[1];if(!this.#E(r,i,1))return;let a=this.#e.shapes[t],o=this.#u[t]??null,[s,c,l]=o===null?wS[a]:[o.width,o.height,o.depth],u=this.#h.camera.zoom>=rC;for(let t=this.#w.get(e)??0;t>0;t--,n[2]+=cC)this.#O(r,n[2],i,s+.2,cC,l+.2,this.#C,this.#S,11);if(o!==null&&u&&v9(this.#l.get(o.mesh),r,n[2],i,1,this.#C,this.#S)||this.#O(r,n[2],i,s,c,l,this.#C,this.#S,11),!u)return;let d=n[2]+c,f=this.#e.needs[t].length>0;o===null&&a>=5&&f&&(this.#O(r-.08,d,i,.34,.2,.44,this.#C,this.#S,11),a===6&&this.#O(r-.08,d+.2,i,.24,.05,.3,this.#C,this.#S,11));let p=this.#g.units.variant[e];if(!this.#e.variants||p===0||!(a===2||a>=5))return;let m=yS(this.#h.theme.name===`dark`?TS:this.#h.theme.ground,1),[h,g,_]=o?.mark??[s/2-.12,-.02,c];for(let e=0;e<Math.min(3,p);e++)this.#O(r+h,n[2]+_,i+g-.18+e*.18,.1,.02,.1,this.#C,m,1)}},pC={empty:{strength:0,kind:11},running:{strength:.8,kind:11},overrun:{strength:.45,kind:11},blocked:{strength:.45,kind:12},down:{strength:1,kind:11},setup:{strength:.45,kind:13},stopped:{strength:.22,kind:13},off:{strength:0,kind:11}},mC={working:{strength:.9,kind:11},break:{strength:.45,kind:12},planned_stop:{strength:.35,kind:13},off:{strength:.18,kind:11}};function hC(e,t,n,r){let{points:i,distance:a,length:o}=e,s=i[0],c=i[i.length-1],l=Math.hypot(s[0]-t[0],s[1]-t[1]),u=Math.hypot(n[0]-c[0],n[1]-c[1]),d=r*(l+o+u);if(d<l){let e=d/l;n[0]=t[0]+(s[0]-t[0])*e,n[1]=t[1]+(s[1]-t[1])*e,n[2]=t[2]+(.3-t[2])*e;return}if((d-=l)<=o){let e=1;for(;e<i.length-1&&d>a[e];)e++;let t=i[e-1],r=i[e],o=(d-a[e-1])/(a[e]-a[e-1]||1);n[0]=t[0]+(r[0]-t[0])*o,n[1]=t[1]+(r[1]-t[1])*o,n[2]=.3;return}let f=u>0?(d-o)/u:1;n[0]=c[0]+(n[0]-c[0])*f,n[1]=c[1]+(n[1]-c[1])*f,n[2]=.3+(n[2]-.3)*f}function gC(e){let{left:t,right:n,back:r,front:i}=e.bounds,a=Math.floor((t-10)/.56)*.56,o=Math.floor((r-10)/.56)*.56,s=Math.min(4096,Math.ceil((n+10-a)/.56)),c=Math.min(4096,Math.ceil((i+10-o)/.56));return{x:a,z:o,width:s*.56,depth:c*.56,columns:s,rows:c}}function _C(e){try{return localStorage.getItem(`taktsim.${e}`)}catch{return null}}function vC(e,t){try{localStorage.setItem(`taktsim.${e}`,t)}catch{}}var yC=6,bC=18,xC=84,SC=6,CC=800,wC=e=>![`Source`,`Sink`,`Buffer`,`Line`,`ShiftCalendar`,`Operator`,`Equipment`].includes(e.type),TC=class{#e;#t;#n;#r;#i;#a;#o;#s=[];#c=-1;#l=!1;#u=-1;#d=!0;#f=!1;#p=0;#m;#h;constructor(e,t,n,r,i,a,o,s){this.#o=s,this.#m=a?.overview.till??0,this.#h=o+CC,this.#e=e.querySelector(`canvas`),this.#t=t,this.#n=n,this.#r=r,this.#i=i,this.#a=r.model.parts.findIndex(e=>e.type===`ShiftCalendar`);let c=Math.min(8,r.model.parts.filter(wC).length),l=Math.max(3,c)*15+bC+(this.#a>=0?yC:0);e.parentElement.style.height=`${String(l)}px`}speak(e){this.#o=e,this.change(this.#c)}change(e){this.#c=e,this.#f=!this.#d,this.#d=!0}update(e){let{overview:t,complete:n}=this.#r,r=n&&t.till>=this.#r.end;if(!r&&t.till<this.#m&&e<this.#h)return;if(this.#f){this.#f=!1;return}let i=t.till!==this.#u;!this.#d&&r===this.#l&&(!i||e-this.#p<200)||(this.#d=!1,this.#l=r,this.#u=t.till,this.#p=e,this.#s=function(e,t,n,r,i){let a=e[i];if(a!==void 0&&(wC(a)||C3(a)||a.type===`Line`))return[i];let o=e=>t.places[e].x*1e3+t.places[e].z,s=(e,t)=>o(e)-o(t),c=e.filter(wC).map(e=>e.index);return c.sort(s),c.length<=8?c:(r&&c.sort((e,t)=>n.lost[t]-n.lost[e]),c.slice(0,8).sort(s))}(this.#r.model.parts,this.#i,t,r,this.#c),this.#_())}point(e,t){let{width:n,height:r}=this.#e.getBoundingClientRect(),i=this.#g,a=Math.floor((t-i)/(r-bC-i)*this.#s.length),o=this.#r.model.parts[this.#s[Math.max(0,Math.min(this.#s.length-1,a))]??-1],s=ov(m1(this.#r,e/n),this.#r.model.local,this.#o,!1);this.#n.textContent=o===void 0?s:`${s}  ${o.id}`,this.#n.hidden=!1;let c=Math.max(70,this.#n.offsetWidth/2);this.#n.style.left=`${String(Math.max(c,Math.min(n-c,e)))}px`}leave(){this.#n.hidden=!0}get#g(){return this.#a>=0?yC:0}#_(){let e=this.#e,{courses:t,till:n}=this.#r.overview,{parts:r}=this.#r.model,i=this.#g;this.#t.style.paddingTop=`${String(i)}px`,this.#t.style.paddingBottom=`${String(bC)}px`,this.#t.replaceChildren(...this.#s.map(e=>{let t=document.createElement(`div`);return t.textContent=r[e].id,t}));let{width:a,height:o}=e.getBoundingClientRect();if(a===0)return;let s=Math.min(2,devicePixelRatio);e.width=Math.round(a*s),e.height=Math.round(o*s);let c=e.getContext(`2d`);c.scale(s,s);let l=getComputedStyle(document.documentElement),u=e=>l.getPropertyValue(`--${e}`).trim(),d=new EC(c,u,1/s),f=a*Math.max(0,Math.min(1,p1(this.#r,n))),p=(o-bC-i)/Math.max(1,this.#s.length);this.#a>=0&&this.#v(d,t[this.#a],0,3,a,f),this.#s.forEach((e,n)=>{let r=i+n*p+1.5;d.base(r+p-4,f),this.#v(d,t[e],r,p-3,a,f)}),this.#y(c,u,a,o)}#v(e,t,n,r,i,a){let o=t.fill!==null,s=e.point,c=e=>Math.floor(e/i*x7+1e-6),l=0,u=`dark`;for(let i=0;i<a;i+=s){let a=Math.min(x7-1,c(i)),{look:d,level:f}=C7(t,a,Math.max(a+1,Math.min(x7,c(i+s))));d!==u&&(e.look(u,l,n,i-l,r),l=i,u=d),(d===`dark`||d===`lit`)&&e.level(f,i,n,r,o)}e.look(u,l,n,a-l,r)}#y(e,t,n,r){let{from:i,horizon:a,model:o}=this.#r,s=a-i;e.font=`12px "JetBrains Mono", monospace`,e.textAlign=`left`;let c=function(e,t,n,r){let i=(e=>cv.find(t=>t>=e)??Math.ceil(e/604800)*604800)(t);if(n.length===0){let t=[];for(let n=0;n<=e*lv;n+=i)t.push({time:n,text:i>=86400?`${String(Math.round(n/86400))}d`:uv(nv(n))});return t}let a=dv(e,i,n,r);return i<=86400||a.filter(({time:n})=>n<e-.3*t).length>1?a:dv(e,Math.ceil(t/86400)*86400,n,r)}(a,xC/n*s,o.local,this.#o).filter(({time:e})=>e>=i).map(({time:t,text:r})=>{let i=e.measureText(r).width,a=p1(this.#r,t)*n,o=a-i/2,s=Math.max(0,Math.min(n-i,o));return{x:a,text:r,left:s,right:s+i,moved:s!==o}});c.forEach(({x:i,text:a,left:o,right:s,moved:l},u)=>{e.fillStyle=t(`line`),e.fillRect(Math.min(i,n-1),r-bC,1,5),i>n-24&&i<n-1||l&&(s+SC>(c[u+1]?.left??1/0)||o-SC<(c[u-1]?.right??-1/0))||(e.fillStyle=t(`ink-muted`),e.fillText(a,o,r-2))})}},EC=class{point;#e;#t;#n;#r;#i;constructor(e,t,n){this.#e=e,this.#t=t,this.point=n;let r=(r,i,a)=>{let o=document.createElement(`canvas`);o.width=o.height=r/n;let s=o.getContext(`2d`);s.scale(1/n,1/n),s.strokeStyle=s.fillStyle=t(i),a(s);let c=e.createPattern(o,`repeat`);return c.setTransform(new DOMMatrix().scale(n)),c};this.#n=r(6,`ink-muted`,e=>{e.lineWidth=1.8;for(let t of[-6,0,6])e.beginPath(),e.moveTo(t-1,7),e.lineTo(t+7,-1),e.stroke()}),this.#r=r(4,`ink-muted`,e=>{e.fillRect(0,0,2,2)}),this.#i=r(8,`ground`,e=>{e.lineWidth=1.6,e.beginPath(),e.moveTo(-1,-1),e.lineTo(9,9),e.moveTo(9,-1),e.lineTo(-1,9),e.stroke()})}base(e,t){this.#s(this.#t(`unlit`),.6,0,e,t,1)}level(e,t,n,r,i){if(e<=0)return;let a=Math.max(1,r*e);this.#s(this.#t(`ink`),i?e>=1?1:.62:.3+.6*e,t,n+r-a,this.point,a)}look(e,t,n,r,i){if(r<=0)return;let a=this.#t(`ink-muted`);switch(e){case`dark`:case`lit`:return;case`down`:this.#s(this.#t(`signal`),1,t,n,Math.max(1,r),i),this.#s(this.#i,1,t,n,r,i);return;case`blocked`:this.#s(this.#n,1,t,n,r,i);return;case`unattended`:this.#a(this.#t(`ink`),t,n,r,i);return;case`unequipped`:for(let e of[n,n+(i-2)/2,n+i-2])this.#s(this.#t(`ink`),.8,t,e,r,2);return;case`setup`:this.#s(this.#r,1,t,n,r,i);return;case`held`:this.#s(a,.6,t,n+i/2,r,i/2);return;case`stopped`:this.#o(a,2,t,n,r,i);return;case`break`:this.#o(a,5,t,n,r,i);return;case`off`:this.#s(this.#t(`unlit`),1,t,n+i/2,r,1)}}#a(e,t,n,r,i){for(let a of[n,n+i-1])this.#s(e,.8,t,a,r,1);for(let a of[t,t+r-1])this.#s(e,.8,a,n,Math.min(1,r),i)}#o(e,t,n,r,i,a){for(let o=Math.ceil(n/(2*t))*2*t;o<n+i;o+=2*t)for(let s of[r,r+a-1])this.#s(e,1,o,s,Math.min(t,n+i-o),1)}#s(e,t,n,r,i,a){this.#e.globalAlpha=t,this.#e.fillStyle=e,this.#e.fillRect(n,r,i,a),this.#e.globalAlpha=1}},ew={_comment:`Design tokens of the documentation site, from the Taktsim design system. The single source for website/theme/tokens.css (generated), the concept scripts' SVGs and the in-browser components. Regenerate with: python3 docs/concepts/scripts/build_all.py`,color:{ground:{dark:`#0A0A0A`,light:`#FFFFFF`,usage:`Page background.`},surface:{dark:`#141414`,light:`#F2F2EF`,usage:`Panels, code blocks, figure backgrounds.`},unlit:{dark:`#2A2A2A`,light:`#D9D9D3`,usage:`Unlit steps; decorative only.`},line:{dark:`#333333`,light:`#C9C9C2`,usage:`Hairlines, axes, outlines of empty steps.`},ink:{dark:`#E8E8E3`,light:`#0A0A0A`,usage:`Text, lit steps, data marks.`},"ink-muted":{dark:`#8A8A85`,light:`#55554F`,usage:`Labels, metadata, secondary marks.`},acid:{dark:`#D4FF00`,light:`#D4FF00`,usage:`The firing step: one highlighted element per figure.`},keyline:{dark:`#D4FF00`,light:`#0A0A0A`,usage:`Outline of acid marks; on light grounds it keeps acid visible.`},signal:{dark:`#FF6B4A`,light:`#C2410C`,usage:`Machine down: the one colour besides acid, for failures only.`}},font:{mono:`"JetBrains Mono", ui-monospace, monospace`,sans:`"Inter", system-ui, sans-serif`},states:{_comment:`Machine states. Each is told apart by fill and pattern, not by colour alone.`,working:{label:`working`,fill:`ink`,pattern:`solid`},starved:{label:`starved`,fill:`none`,pattern:`outline`},blocked:{label:`blocked`,fill:`ink-muted`,pattern:`hatch`},down:{label:`down`,fill:`signal`,pattern:`solid`},setup:{label:`setup`,fill:`ink-muted`,pattern:`dots`}}},tw=e=>{let t=t=>Number.parseInt(e.slice(t,t+2),16)/255;return[t(1),t(3),t(5)]};function nw(e,t){let n=ew.color;return{name:e,ground:tw(n.ground[e]),ink:tw(n.ink[e]),muted:tw(n[`ink-muted`][e]),signal:tw(n.signal[e]),acid:tw(n.acid[e]),line:tw(t.line),top:tw(t.top),front:tw(t.front),side:tw(t.side),floor:t.floor}}var rw={dark:nw(`dark`,{line:`#4a4a47`,top:`#1d1d1c`,front:`#131313`,side:`#0e0e0e`,floor:.1}),light:nw(`light`,{line:`#a3a39b`,top:`#ffffff`,front:`#ecece7`,side:`#dfdfd8`,floor:.07})},iw=[`So`,`Mo`,`Di`,`Mi`,`Do`,`Fr`,`Sa`],aw=e=>e===1?`1 Wert`:`${String(e)} Werten`,ow=(e,t)=>t?e===1?`1 Schicht`:`${String(e)} Schichten`:e===1?`1 Zeitraum`:`${String(e)} Zeiträume`,sw=e=>String(e).padStart(2,`0`);function cw(e){let t=String(e.at(-1)??``);return e.length<2?`Stillstand ${t}`:`die Stillstände ${e.slice(0,-1).join(`, `)} und ${t}`}var lw=e=>e===1?`1 Stillstand`:`${String(e)} Stillstände`,uw={language:`de`,number:(e,t)=>e.toFixed(t).replace(`.`,`,`),date:(e,t,n,r)=>`${iw[e]} ${sw(t)}.${sw(n+1)}.${r===null?``:String(r)}`,days:(e,t)=>{let n=`${sw(t.day)}.${sw(t.month+1)}.${String(t.year)}`;return e.year===t.year?e.month===t.month?e.day===t.day?n:`${sw(e.day)}. bis ${n}`:`${sw(e.day)}.${sw(e.month+1)}. bis ${n}`:`${sw(e.day)}.${sw(e.month+1)}.${String(e.year)} bis ${n}`},sinceStart:`seit Start`,station:{idle:`frei`,busy:`arbeitet`,blocked:`steht: nächste Station voll`,starved:`wartet auf Teile`,unattended:`wartet auf Personal`,unequipped:`wartet auf Betriebsmittel`,down:`gestört`,setup:`rüstet um`,stopped:`in einem geplanten Halt`,off:`planmäßig aus`,waiting:`gibt Teile frei`,held:`wartet, bis die Linie weiterrückt`,advance:`wartet, bis die Linie weiterrückt`,lineEmpty:`wartet, bis die Linie vor dem Umrüsten leer ist`,lineChangeover:`wartet, bis die Linie umgerüstet ist`},line:{empty:`leer`,running:`läuft`,overrun:`wartet auf eine späte Station`,blocked:`steht: nächste Station voll`,down:`gestört`,setup:`rüstet gemeinsam um`,stopped:`in einem geplanten Halt`,off:`planmäßig aus`},calendar:{working:`Arbeitszeit`,break:`Pause`,off:`planmäßig aus`,planned_stop:`geplanter Halt`},short:{lineEmpty:`wartet auf das Umrüsten`,lineChangeover:`wartet auf das Umrüsten`},onLine:{blocked:`steht oder wartet auf die Linie`,starved:`wartet auf Teile oder die Linie`},stationDoes:{idle:e=>`${e} hat gerade nichts zu tun.`,busy:e=>`${e} arbeitet noch.`,blocked:e=>`${e} kann sein Teil nicht weitergeben.`,starved:e=>`${e} wartet auf Teile.`,down:e=>`${e} ist gestört.`,unattended:e=>`${e} wartet auf Personal.`,unequipped:e=>`${e} wartet auf Betriebsmittel.`,setup:e=>`${e} rüstet um.`,stopped:e=>`${e} ist in einem geplanten Halt.`,off:e=>`${e} ist planmäßig aus.`,waiting:e=>`${e} hat das nächste Teil noch nicht freigegeben.`,held:e=>`${e} wartet, bis die Linie weiterrückt.`,advance:e=>`${e} wartet, bis die Linie weiterrückt.`,lineEmpty:e=>`${e} wartet, bis die Linie vor dem Umrüsten leer ist.`,lineChangeover:e=>`${e} wartet, bis die Linie umgerüstet ist.`},stationStops:{breakdown:(e,t)=>`${e} ist gestört: ${t}.`,planned:(e,t)=>`${e} ist in einem geplanten Halt: ${t}.`},lineDoes:{empty:e=>`${e} ist leer.`,running:e=>`${e} läuft.`,overrun:e=>`${e} wartet auf eine späte Station.`,blocked:e=>`${e} kann ihre Teile nicht weitergeben.`,down:e=>`${e} ist gestört.`,setup:e=>`${e} rüstet um.`,stopped:e=>`${e} ist in einem geplanten Halt.`,off:e=>`${e} ist planmäßig aus.`},holds:(e,t,n)=>t===0?`${e} ist leer.`:t>=n?`${e} ist voll.`:`${e} hat ${String(t)} von ${String(n)}.`,tasks:{repair:`Reparatur`,changeover:`Umrüsten`,load:`Beladen`,cycle:`Arbeit von Hand`,unload:`Entladen`},freeOf:(e,t)=>`${String(e)} von ${String(t)} frei`,group:{busy:e=>`${String(e)} an einer Station`,walking:e=>`${String(e)} unterwegs`,free:e=>`${String(e)} frei`,missing:e=>`${String(e)} ${e===1?`fehlt`:`fehlen`}`,off:e=>`${String(e)} nicht da`},comes:(e,t)=>`${e}: ${String(t)} unterwegs oder schon da.`,groupDoes:(e,{busy:t,walking:n,free:r,missing:i,off:a})=>(t+n+r===0?`${e}: niemand ist da.`:r>0?`${e}: ${String(r)} von ${String(t+n+r+i+a)} frei, aber es braucht mehr, oder eine andere Aufgabe ist vorher dran.`:`${e}: ${t+n===1?`die einzige Person, die da ist, ist`:`alle ${String(t+n)}, die da sind, sind`} an einer anderen Station.`)+(i>0?` ${String(i)} ${i===1?`fehlt`:`fehlen`}.`:``),personDoes:{busy:(e,t)=>`an ${e}: ${t}`,walking:(e,t)=>`geht zu ${e}: ${t}`,free:()=>`frei`,missing:()=>`fehlt`,off:()=>`nicht da`},here:{busy:e=>`hier: ${e}`,walking:e=>`unterwegs: ${e}`},people:`Personal`,peopleHere:`Personal hier`,peopleShares:`Zeit der Personen bisher`,peopleShare:{busy:`an einer Station`,walking:`unterwegs`,free:`frei`,missing:`fehlt`,off:`nicht da`},pieces:{held:e=>`${String(e)} in Benutzung`,returning:e=>`${String(e)} auf dem Rückweg`,free:e=>`${String(e)} frei`},piecesAt:(e,t)=>`${String(e)} an ${t}`,gearDoes:(e,{held:t,returning:n,free:r},i)=>`${e}: ${[...t===0?[]:[`${String(t)} in Benutzung${i===``?``:` (${i})`}`],...n===0?[]:[`${String(n)} auf dem Rückweg`],...r===0?[]:[`${String(r)} frei`]].join(`, `)}.`,pieceDoes:{held:(e,t)=>`an ${e}, seit ${t} bei seinem Teil`,returning:(e,t)=>`auf dem Rückweg, seit ${t}`,free:(e,t)=>`frei, seit ${t}`},pieceHere:e=>`seit ${e} bei seinem Teil`,equipment:`Betriebsmittel`,equipmentHere:`Betriebsmittel hier`,wantIt:`Warten auf ein Stück`,pieceShares:`Zeit der Stücke bisher`,pieceShare:{held:`in Benutzung`,returning:`auf dem Rückweg`,free:`frei`},by:e=>`von ${e}`,clearedBy:e=>`behoben von ${e}`,byNumber:(e,t)=>`${String(e)} aus ${t}`,or:` oder `,nextAdvance:`Das nächste Teil kommt mit dem nächsten Takt.`,andMore:e=>e===1?`Und 1 weitere.`:`Und ${String(e)} weitere.`,oneRun:e=>e===null?`ein Lauf`:`ein Lauf, Seed ${String(e)}`,delivered:`bisher geliefert`,perHour:e=>`${e} pro Stunde bisher, in einem Lauf`,onTheLine:`Teile auf der Linie`,brokenDown:`Stationen gestört`,stations:`Stationen`,noErrorBar:`Ein einzelner Lauf, deshalb ohne Fehlerbalken. Mit Fehlerbalken: taktsim run <model> --seed 1..20`,wholeLine:`Ganze Linie`,working:e=>`arbeitet ${e}`,since:(e,t)=>`${e}, seit ${t}`,over:e=>`über ${e}`,workingOn:(e,t)=>`Bearbeitet ${e}, zu ${t} fertig.`,unit:`ein Teil`,variant:e=>`Variante ${e}`,order:e=>`Auftrag ${e}`,unitsOf:(e,t)=>`${String(e)} von ${String(t)}`,nextToLeave:`Darin, das nächste zuerst`,byArrival:`Darin, am längsten hier zuerst`,byPriority:`Als nächstes geht das Teil mit der höchsten Priorität. Prioritäten sind hier nicht zu sehen.`,nothingInside:`Im Moment nichts.`,needs:e=>`In den Ablagen, für eine Einheit ${e}`,has:(e,t)=>`${String(e)}, nötig ${String(t)}`,waitingInFront:`Wartet davor`,timeSoFar:`Zeit bisher`,fromTheModel:`Aus dem Modell`,kindsOfStop:`Ihre Stillstände, aus dem Modell`,kindOfStop:(e,t,n)=>`${e?`geplant`:`Störung`}, nach ${t}, dauert ${n}`,stopAfter:{calendar_time:e=>`${e} Kalenderzeit`,running_time:e=>`${e} Arbeit`,cycles:e=>e===`1`?`jeder Bearbeitung`:`${e} Bearbeitungen`},takt:`Takt`,first:{title:`Was zuerst ändern`,goal:(e,t)=>`Für ${e?`mehr`:`weniger`} ${t}`,metrics:{throughput:`Teile pro Stunde`,delivered:`fertige Teile`,lead_time:`Durchlaufzeit`,wip:`Bestand in der Linie`,scrapped:`Ausschuss`,oee:`Gesamtanlageneffektivität (OEE)`},one:`Die erste bringt am meisten von allem, was versucht wurde.`,several:e=>`Eine von ${String(e)} bringt am meisten, aber sie sind nicht zu unterscheiden. Mehr Läufe würden es zeigen.`,none:`Keine Änderung hilft nachweislich.`,oneRun:`Aus einem Lauf lässt sich nichts sagen. Nimm ein Experiment mit --seed 1..20.`,notJudged:`Keine Änderung ist als besser beurteilt.`,sameGain:`Was hier hilft, bringt in jedem Lauf gleich viel oder ist aus zu wenigen bekannt. Wie sicher es ist, lässt sich deshalb nicht sagen.`,step:e=>`Jede ist ein kleiner Schritt, versucht in ${e===1?`einem Lauf`:`${String(e)} Läufen`}. Die Kosten sind nicht berücksichtigt.`,fromTo:(e,t)=>`von ${e} auf ${t}`,tenthLess:`10 % weniger`,stops:`Halte`,places:`Plätze`,triedHere:`Hier versucht, und was es bringt`,shows:e=>e===1?`Was der Lauf davon zeigt`:`Was ${String(e)} Läufe davon zeigen`,evidence:{stop_share:`angehalten`,stops:`Anzahl der Halte`,setup_share:`rüstet um`,setups:`Anzahl der Umrüstungen`,scrap:`Ausschussanteil`,rework:`Nacharbeit`},worse:e=>`${e}, schlechter`,noDifference:`kein Unterschied`,mayBeChance:e=>`${e}, kann Zufall sein`,unjudged:e=>`${e}, nicht beurteilt`,failed:`der Lauf ist gescheitert`,noValue:`kein Wert`},fit:{title:`Verglichen mit den Messdaten`,otherLine:`Das Dokument gehört zu einer anderen Linie als der gezeigten, deshalb stehen seine Werte nicht hier. Vergleiche oder kalibriere diese Linie und öffne sie mit ihrem Dokument.`,nothingHere:e=>`Von ${e} wurde kein gemessener Wert verglichen.`,simulated:`Simuliert`,measured:`Gemessen`,gap:`Abweichung`,allowed:`Erlaubte Abweichung`,ofMeasured:e=>`${e} des Messwerts`,both:(e,t)=>`Simuliert ${e}, gemessen ${t}`,verdicts:{differs:`passt nicht`,not_judged:`nicht geprüft`,cannot_tell_yet:`noch nicht zu sagen`,agrees:`passt`},gapTooLarge:`Abweichung größer als erlaubt`,reasons:{no_spread:`keine Streuung, an der man messen kann: mehr Seeds rechnen oder mehr Zeiträume vergleichen`,undefined_in_run:`das Modell hat in manchen Läufen keinen Wert`,no_measured_value:`die Daten haben in keinem Zeitraum einen Wert`,readings_fall_short:`die Daten hören zu früh auf oder fangen zu spät an`,too_few_readings:`zu wenige Messungen`,too_few_runs:`zu wenige Läufe des Modells`,matching_entity:`die Daten haben keine passende Zeile`,matching_start:`die Daten sind aus einer anderen Zeit als der Lauf`,longer_run:`nicht fertig, bevor der Lauf endet`,varying_times:`keine Streuung, an der man messen kann: die Zeiten des Modells sind immer gleich`},or:` oder `,finished:e=>`Auftrag ${e} fertig nach`,data:(e,t)=>`Daten: ${e} ${t}`,parts:{held_out:(e,t)=>`Für die Prüfung zurückgehalten, ${ow(e,t)}`,fitted:(e,t)=>`Daran angepasst, ${ow(e,t)}`,compared:(e,t)=>`Verglichen, ${ow(e,t)}`},misses:(e,t)=>`${String(e)} von ${String(t)} ${e===1?`passt`:`passen`} nicht`,calibration:{calibrated:`Kalibriert: Das angepasste Modell passt bei jedem Wert zu den Daten, auch zu denen, die es nicht kannte.`,partially_calibrated:`Teilweise kalibriert: Nichts in den Daten widerspricht dem angepassten Modell, aber es sind zu wenige, um jeden Wert zu bestätigen. Es kann noch danebenliegen.`,rejected:`Abgelehnt: Das angepasste Modell passt nicht zu den Daten. Andere Zahlen für die angepassten Werte reichen nicht, um das Gemessene zu erklären.`,cannot_tell_yet:`Noch nicht zu sagen: Die Daten reichen nicht, um das angepasste Modell bei jedem Wert zu prüfen.`},rejectedLater:`Abgelehnt: Das Modell passt zu den Zeiträumen, an die es angepasst wurde, aber nicht zu den späteren. Hat sich dazwischen in der Fabrik etwas geändert?`,reachesLimit:`Teilweise kalibriert: Nichts in den Daten widerspricht dem angepassten Modell, aber ein angepasster Wert kann jenseits seiner Grenzen liegen. Es kann noch danebenliegen.`,atLimit:(e,t)=>`${e} ${t===1?`ging`:`gingen`} bis an die Grenze von \`within\`. Setze sie weiter, wenn eine größere Änderung plausibel ist. Sonst fehlt etwas im Modell.`,differ:(e,t)=>`Bei ${String(e)} von ${aw(t)} passt das Modell nicht zu den Daten.`,unchecked:(e,t)=>`${String(e)} von ${aw(t)} ließen sich nicht prüfen.`,untold:(e,t)=>`Nichts in den Daten widerspricht dem Modell, aber ${String(e)} von ${aw(t)} sind noch nicht zu beurteilen.`,match:e=>`Das Modell passt zu den Daten, bei ${e===1?`dem einen geprüften Wert`:`allen ${String(e)} geprüften Werten`}.`,about:e=>`Simuliert ist ${e===1?`der Wert aus einem Lauf`:`das Mittel aus ${String(e)} Läufen`}, nicht aus dem gezeigten Lauf. Ein Wert passt nicht, wenn er stärker abweicht, als erlaubt ist und der Zufall erklärt.`,marked:`In der Zeichnung steht ≠, wo ein Wert nicht passt.`,doubts:e=>`Die Daten haben vielleicht Lücken oder Fehler, die nur die Fabrik beurteilen kann (${String(e)}): taktsim check-data nennt jede Stelle.`,madeWith:e=>`Geprüft mit taktsim ${e}, einer anderen Version als der, die es zeigt.`},stops:{title:e=>`Was jeder Stillstand gekostet hat, ${e}`,delivered:`an diesem Tag bisher fertig`,made:(e,t)=>[e===null?`Die Daten zählen nicht, was die Linie gemacht hat.`:`Die Linie hat ${e} Teile gemacht.`,...t===null?[]:[`Mit denselben Stillständen macht das Modell ${t}.`]].join(` `),missing:e=>`Es fehlen ${e} Teile, die kein Stillstand erklärt, mehr als sonst. Suche zuerst nach einem Stillstand, den niemand notiert hat, dann nach langsameren Takten und fehlenden Leuten.`,more:e=>`Die Linie hat ${e} Teile mehr gemacht, als die Stillstände und ein üblicher Tag erklären. Suche zuerst nach einem Stillstand, der kürzer war als notiert.`,explained:(e,t)=>`Diese Stillstände erklären den Tag. Daneben hat die Linie ${e} Teile ${t?`mehr`:`weniger`} gemacht als sonst, was Zufall sein kann.`,usually:(e,t)=>`Sonst macht sie ${e} ${t?`mehr`:`weniger`} als das Modell.`,cannotTell:{too_few_days:e=>`Was die Stillstände gekostet haben, ist noch nicht zu sagen: Dafür braucht es mindestens 10 gewöhnliche Tage davor, und die Daten haben ${String(e)}.`,differs:()=>`Was die Stillstände gekostet haben, ist nicht zu sagen: An den gewöhnlichen Tagen davor passt das Modell nicht zur Linie. Kalibriere es zuerst.`,not_shown_within:()=>`Was die Stillstände gekostet haben, ist noch nicht zu sagen: Die gewöhnlichen Tage davor sind zu wenige, um zu zeigen, dass das Modell zur Linie passt.`,no_orders:()=>`Das Modell hat an diesem Tag keinen Auftrag: Die bis dahin freigegebenen waren vorher fertig. Hatte die Linie einen, trage ihn ein.`,no_count:()=>`Ohne eine Zählung der Teile ist nicht zu sagen, ob welche fehlen.`,max_seconds:()=>`Die Zeit war um, bevor der Tag gespielt war. Gib mit --max-seconds mehr.`},noAnswer:`Was die Stillstände gekostet haben, ist nicht zu sagen.`,none:`In der Arbeitszeit dieses Tages ist kein Stillstand notiert.`,fromBefore:(e,t,n)=>`An ${e} begann ${t} vor diesem Tag, ${n}, und ging in ihn hinein. Das wird mitgespielt, ist aber weder in den Kosten noch in ihrer Summe.`,list:(e,t)=>`${lw(e)}${t?` und die Teile, die jeder gekostet hat`:``}`,howTo:`Nimm das Häkchen weg, um den Tag ohne einen Stillstand zu sehen. Ein Klick auf einen Stillstand geht zu seiner Station, als er begann.`,has:e=>`Der Tag hat Stillstand ${String(e)}`,at:e=>`${e} Uhr`,notTried:`nicht geprüft`,whyNotTried:{max_stops:e=>`Nicht geprüft: ${lw(e)}, denn die anderen dauerten länger. Mit --max-stops werden mehr geprüft.`,max_seconds:e=>`Nicht geprüft: ${lw(e)}, denn die Zeit war um. Gib mit --max-seconds mehr.`},refused:`Der Tag bleibt, wie er war: taktsim hat die Änderung nicht angenommen.`,ifWaiting:(e,t)=>`oder ${e}, wenn ${cw(t)} auf seine Leute gewartet ${t.length===1?`hat`:`haben`}`,trying:e=>`Der Tag läuft ohne ${cw(e)}. Wie viel er mehr macht, wird noch gerechnet …`,notKnown:e=>`Der Tag läuft ohne ${cw(e)}. Wie viel er mehr macht, ließ sich nicht rechnen.`,without:(e,t)=>`Ohne ${cw(e)} macht der Tag ${t} Teile mehr.`,all:e=>`Alle Stillstände zusammen haben ${e} Teile gekostet.`,hid:e=>`Einzeln ergeben sie ${e}: Ein Stillstand war hinter einem anderen versteckt.`,wonTwice:e=>`Einzeln ergeben sie ${e}: Ohne den einen oder den anderen gewinnt die Linie dieselben Teile.`,putAllBack:`Alle Stillstände wie gewesen`,tooHigh:e=>`Gezeigt wird ein Lauf. Die Kosten sind, was der Tag ohne den Stillstand mehr macht${e>1?`, im Mittel über ${String(e)} Läufe`:``}, alle anderen wie notiert. Sie sind zu hoch, denn ohne ihn wäre die Linie länger gelaufen und hätte öfter gestanden.`,stillDrawn:e=>`Nicht jeder Stillstand dieses Tages ist bekannt: Manche von ${e} sind ausgelost, wie an jedem anderen Tag.`,unused:e=>`Die Daten des Tages haben auch ${e}, was keine Prüfung verwendet. Wenn das ein Grund für einen Stillstand ist, trage es in die Prüfungen ein.`},orders:{title:`Aufträge am Ende des Laufs`,wholeRun:`Über den ganzen Lauf, nicht bis zum gezeigten Moment. Ein Klick auf einen fertigen Auftrag führt zu dem Moment, in dem sein letztes Teil die Linie verlassen hat.`,onTime:`Pünktlich`,inFull:`Pünktlich und vollständig`,ofDue:(e,t,n)=>`${String(e)} von ${String(t)} fälligen (${n})`,noneDue:`Keiner ist vor dem Ende des Laufs fällig.`,states:{late:e=>`Verspätet (${String(e)})`,open:e=>`Noch offen (${String(e)})`,on_time:e=>`Pünktlich (${String(e)})`,not_due:e=>`Noch nicht fällig (${String(e)})`},lateBy:e=>`${e} zu spät`,lateSoFar:e=>`bisher ${e} zu spät`,earlyBy:e=>`${e} vor Termin`,justOnTime:`pünktlich`,due:e=>`fällig ${e}`,complete:e=>`fertig ${e}`,left:e=>`${e===1?`1 Teil fehlt`:`${String(e)} Teile fehlen`} noch, in der Linie oder nicht freigegeben`,nothingLeft:`alle Teile waren Ausschuss`,scrapped:e=>e===1?`1 Teil Ausschuss`:`${String(e)} Teile Ausschuss`},more:e=>`${String(e)} weitere zeigen`,results:{title:`Ergebnisse am Ende des Laufs`,wholeRun:`Über den ganzen Lauf, nicht bis zum gezeigten Moment.`,after:(e,t,n)=>`Von ${e} bis ${t} des Laufs, nicht bis zum gezeigten Moment. Was davor liegt, ist die Einlaufzeit, ${n}, und zählt nicht mit.`,foundInRun:`in diesem Lauf gefunden`,asStated:`wie im Modell angegeben`,tooShort:`Der Lauf ist zu kurz, um seine Einlaufzeit zu zeigen, deshalb gibt es hier keine Werte.`,mayBeLonger:`Die Einlaufzeit kann länger sein, als der Lauf zeigen konnte: Versuche einen längeren Lauf (horizon).`,exact:`Das Modell zieht keine Zufallszahlen, deshalb ergibt jeder Lauf diese Zahlen.`,time:`Durchlaufzeit im Mittel`,timeTo:e=>`Durchlaufzeit bis ${e} im Mittel`,stations:`OEE jeder Station`,factors:{availability:`Verfügbarkeit`,performance:`Leistung`,quality:`Qualität`},noKind:`ohne Art`,stops:`Ihre Stillstände im Lauf, als Anteil der geplanten Zeit`,lineStops:`Was die Linie angehalten hat, als Anteil der geplanten Zeit`,all:`alle zusammen`,count:`Anzahl`,average:`mittlere Dauer`,noValue:`kein Wert`,noValueAs:e=>`kein Wert: ${e}`,nothingToMeasure:`es gab nichts zu messen`,neverCame:`kein Wert: kam nie vor`,noneEnded:`kein Wert: in dieser Zeit ging keiner zu Ende`,shifts:e=>`Schichten von ${e}`,inPart:e=>`${e}, nur zum Teil`,metrics:{throughput:`Teile pro Stunde`,lead_time:`Durchlaufzeit`,wip:`Teile darin`,setup_share:`rüstet um`,stop_share:`angehalten`,stops:`Anzahl der Stillstände`,stop_length:`mittlere Dauer eines Stillstands`},longestStop:`längster Stillstand`,stoppedBy:e=>`angehalten von ${e}`,statistics:{median:`Median`,within:e=>`${e} % der Teile innerhalb von`,longest:`Maximum`,shortest:`Minimum`},inside:(e,t)=>`${t}: ohne ${e===1?`das eine Teil, das`:`die ${String(e)} Teile, die`} am Ende noch darin ${e===1?`war`:`waren`}.`,unjudged:e=>`Die Qualität zählt die Teile nicht mit, die am Ende noch nicht geprüft waren: ${e}.`,ownAverage:e=>`Für ${e} ist keine ideale Bearbeitungszeit angegeben. Die Leistung ist deshalb am eigenen Mittel der Station gemessen: von selbst etwa 100 %, ohne Verluste durch langsames Arbeiten. Mit ideal_cycle_time im Modell zählen sie mit.`,notReported:(e,t)=>`Ohne Ergebnis: ${e}: ${t}.`,andOthers:(e,t)=>`${e} und ${String(t)} weitere`},scrapped:`bisher Ausschuss`,parameters:{cycle_time:`Bearbeitungszeit`,cycle_by:`Bearbeitet von`,inspection_time:`Prüfzeit`,inspect_by:`Geprüft von`,load:`Beladen`,unload:`Entladen`,interarrival:`Zeit zwischen Ankünften`,mtbf:`Zeit zwischen Störungen`,mttr:`Reparaturzeit`,repair_by:`Repariert von`,people:`Personen`,walking_time:`Weg zu einer Station`,missing:`Fehlen zufällig`,count:`Stücke`,return_time:`Rückweg`,uses:`Benutzt bei der Arbeit`,attaches:`Gibt jedem Teil mit`,releases:`Nimmt zurück`,setup:`Umrüsten`,capacity:`Teile zugleich`,scrap_rate:`Ausschuss`,rework_rate:`Nacharbeit`},perVariant:`je Variante`,range:(e,t)=>`${e} bis ${t}`,rangeMostly:(e,t,n)=>`${e} bis ${t}, meist ${n}`,average:e=>`im Mittel ${e}`,inARow:e=>`im Mittel ${e} Schichten am Stück`,weibull:(e,t)=>`Weibull, Skala ${e}, Form ${t}`,eventBefore:`Zum Ereignis davor; mit Umschalt zum Stillstand davor`,eventAfter:`Zum Ereignis danach; mit Umschalt zum Stillstand danach`,toStopBefore:`Zum Stillstand davor`,toStopAfter:`Zum Stillstand danach`,stopsAndWaits:`Stillstände und Wartezeiten`,play:`Abspielen`,pause:`Anhalten`,speed:`Geschwindigkeit`,time:`Zeit im Lauf`,toLight:`Hell`,toDark:`Dunkel`,present:`Präsentieren`,leave:`Beenden (Esc)`,otherLanguage:`EN`,otherLanguageName:`Language: English`,keys:`Tasten und Klicks`,close:`Schließen`,keyList:[[`Klick`,`Station oder Puffer auswählen`],[`Doppelklick, Enter`,`hinfahren`],[`Esc, leerer Boden`,`Auswahl weg, dann ganze Linie`],[`Ausgewähltes ziehen`,`es verschieben`],[`Ziehen, Rad, zwei Finger`,`verschieben und zoomen`],[`Leertaste`,`abspielen oder anhalten`],[`Pfeil links, rechts`,`Ereignis davor, danach`],[`Umschalt mit Pfeil`,`Störung, Umrüsten oder geplanter Halt davor, danach`],[`+ −`,`schneller, langsamer`],[`Tab`,`nächste Station`],[`Strg mit Pfeil`,`Ausgewähltes verschieben`],[`Strg Z`,`Verschieben zurücknehmen`],[`F`,`ganze Linie`],[`P`,`Präsentation`],[`?`,`diese Liste`]],beforeMeasuring:`Misst eine Minute lang, wie flüssig diese Seite hier läuft.
Bitte das Fenster so groß wie den Bildschirm machen und die Seite dann in Ruhe lassen.`,startMeasuring:`Messen`,measuring:(e,t)=>`Misst: ${String(e)} von ${String(t)} fertig. Bitte die Seite in Ruhe lassen.`,notMeasured:e=>`Die Messung ist gescheitert. Bitte noch einmal versuchen.
${e}`,copy:`Kopieren`,copied:`Kopiert`,movedBy:e=>`taktsim view focus hat die Ansicht bewegt: ${e}.`,goBack:`Zurück, wo ich war`,stay:`Hier bleiben`,putBack:`Zurückstellen`,putAllBack:`Alles zurückstellen`,howToMove:`Zum Verschieben ziehen.`,layoutNotRead:e=>`Wo die Stationen stehen, wird nicht aus ${e} gelesen: Die Datei lässt sich nicht laden. So lange lässt sich nichts verschieben.`,shapesNotRead:e=>`${e} lässt sich nicht laden. Zu sehen sind die letzten Formen, die sich laden ließen.`,notSaved:e=>`Die neue Stelle ist nicht gespeichert: ${e}`,layoutChanged:`Die neue Stelle ist nicht gespeichert: Die Datei mit den Stellen hat sich inzwischen geändert. Zu sehen ist der Stand der Datei.`,waitingForRun:`Wartet auf den Lauf…`,waitingForMoment:e=>`Der Lauf ist noch nicht bei ${e}.`,runEnds:e=>`Hier endet der Lauf, bei ${e}.`,runEndsBeforeDay:e=>`Die Aufnahme endete bei ${e}, vor diesem Tag, darum ist der Tag nicht zu sehen. Was seine Stillstände gekostet haben, steht trotzdem fest.`,runEndsBefore:e=>`Der Lauf endet bei ${e}, vor dem gesuchten Moment.`,warnings:e=>e===1?`1 Warnung zum Modell`:`${String(e)} Warnungen zum Modell`,doesNotLoad:e=>`${e} lässt sich nicht laden.`,lastDrawing:`Zu sehen ist die letzte Fassung, die sich laden ließ.`,runStopped:(e,t)=>`Der Lauf von ${e} ist bei ${t} stehen geblieben.`,cannotRun:e=>`${e} lässt sich nicht ausführen.`,inLine:e=>`Zeile ${String(e)}`,found:e=>`Gefunden: ${e}.`,allowed:e=>`Erlaubt: ${e}.`,example:e=>`Beispiel: ${e}`,atTime:e=>`Bei ${e} im Lauf.`,fix:e=>`Abhilfe: ${e.join(`, dann `)}`,set:(e,t)=>`${e} auf ${t} setzen`,remove:e=>`${e} entfernen`,connected:e=>`folgt ${e}`,unreadable:`diese Seite kann nicht lesen, was taktsim view sendet: neu laden`,serverGone:`taktsim view läuft nicht mehr`,notSeen:`Änderungen an der Datei sind nicht zu sehen`,noWebGl:`Dieser Browser kann die Linie nicht zeichnen: WebGL2 ist ausgeschaltet oder fehlt.`},dw=[`Sun`,`Mon`,`Tue`,`Wed`,`Thu`,`Fri`,`Sat`],fw=[`Jan`,`Feb`,`Mar`,`Apr`,`May`,`Jun`,`Jul`,`Aug`,`Sep`,`Oct`,`Nov`,`Dec`],pw=(e,t)=>e===1?`1 ${t}`:`${String(e)} ${t}s`,mw=(e,t)=>pw(e,t?`shift`:`period`);function hw(e){let t=String(e.at(-1)??``);return e.length<2?`stop ${t}`:`stops ${e.slice(0,-1).join(`, `)} and ${t}`}var gw={language:`en`,number:(e,t)=>e.toFixed(t),date:(e,t,n,r)=>`${dw[e]} ${String(t)} ${fw[n]}${r===null?``:` ${String(r)}`}`,days:(e,t)=>{let n=`${String(t.day)} ${fw[t.month]} ${String(t.year)}`;return e.year===t.year?e.month===t.month?e.day===t.day?n:`${String(e.day)} to ${n}`:`${String(e.day)} ${fw[e.month]} to ${n}`:`${String(e.day)} ${fw[e.month]} ${String(e.year)} to ${n}`},sinceStart:`since start`,station:{idle:`idle`,busy:`working`,blocked:`stuck: next station full`,starved:`waiting for parts`,unattended:`waiting for people`,unequipped:`waiting for equipment`,down:`broken down`,setup:`changing over`,stopped:`in a planned stop`,off:`planned time off`,waiting:`releasing parts`,held:`waiting for the line to move`,advance:`waiting for the line to move`,lineEmpty:`waiting for the line to run empty before the changeover`,lineChangeover:`waiting for the line to change over`},line:{empty:`empty`,running:`running`,overrun:`waiting for a late station`,blocked:`stuck: next station full`,down:`broken down`,setup:`changing over together`,stopped:`in a planned stop`,off:`planned time off`},calendar:{working:`working time`,break:`on a break`,off:`planned time off`,planned_stop:`in a planned stop`},short:{lineEmpty:`waiting for the changeover`,lineChangeover:`waiting for the changeover`},onLine:{blocked:`stuck or waiting for its line`,starved:`waiting for parts or its line`},stationDoes:{idle:e=>`${e} has nothing to do right now.`,busy:e=>`${e} is still working.`,blocked:e=>`${e} cannot pass its part on.`,starved:e=>`${e} is waiting for parts.`,down:e=>`${e} is broken down.`,unattended:e=>`${e} is waiting for people.`,unequipped:e=>`${e} is waiting for equipment.`,setup:e=>`${e} is changing over.`,stopped:e=>`${e} is in a planned stop.`,off:e=>`${e} is off, as planned.`,waiting:e=>`${e} has not released the next part yet.`,held:e=>`${e} is waiting for the line to move.`,advance:e=>`${e} is waiting for the line to move.`,lineEmpty:e=>`${e} is waiting for the line to run empty before the changeover.`,lineChangeover:e=>`${e} is waiting for the line to change over.`},stationStops:{breakdown:(e,t)=>`${e} is broken down: ${t}.`,planned:(e,t)=>`${e} is in a planned stop: ${t}.`},lineDoes:{empty:e=>`${e} is empty.`,running:e=>`${e} is running.`,overrun:e=>`${e} is waiting for a late station.`,blocked:e=>`${e} cannot pass its parts on.`,down:e=>`${e} is broken down.`,setup:e=>`${e} is changing over.`,stopped:e=>`${e} is in a planned stop.`,off:e=>`${e} is off, as planned.`},holds:(e,t,n)=>t===0?`${e} is empty.`:t>=n?`${e} is full.`:`${e} holds ${String(t)} of ${String(n)}.`,tasks:{repair:`repair`,changeover:`changeover`,load:`loading`,cycle:`work by hand`,unload:`unloading`},freeOf:(e,t)=>`${String(e)} of ${String(t)} free`,group:{busy:e=>`${String(e)} at a station`,walking:e=>`${String(e)} on the way`,free:e=>`${String(e)} free`,missing:e=>`${String(e)} missing`,off:e=>`${String(e)} off`},comes:(e,t)=>`${e}: ${String(t)} on the way or there.`,groupDoes:(e,{busy:t,walking:n,free:r,missing:i,off:a})=>(t+n+r===0?`${e}: nobody is at work.`:r>0?`${e}: ${String(r)} of ${String(t+n+r+i+a)} free, but more are needed or another task comes first.`:`${e}: ${t+n===1?`the only one at work is`:`all ${String(t+n)} at work are`} busy at another station.`)+(i>0?` ${String(i)} missing.`:``),personDoes:{busy:(e,t)=>`at ${e}: ${t}`,walking:(e,t)=>`walks to ${e}: ${t}`,free:()=>`free`,missing:()=>`missing`,off:()=>`off`},here:{busy:e=>`here: ${e}`,walking:e=>`on the way: ${e}`},people:`People`,peopleHere:`People here`,peopleShares:`Time of the people so far`,peopleShare:{busy:`at a station`,walking:`on the way`,free:`free`,missing:`missing`,off:`off`},pieces:{held:e=>`${String(e)} in use`,returning:e=>`${String(e)} on the way back`,free:e=>`${String(e)} free`},piecesAt:(e,t)=>`${String(e)} at ${t}`,gearDoes:(e,{held:t,returning:n,free:r},i)=>`${e}: ${[...t===0?[]:[`${String(t)} in use${i===``?``:` (${i})`}`],...n===0?[]:[`${String(n)} on the way back`],...r===0?[]:[`${String(r)} free`]].join(`, `)}.`,pieceDoes:{held:(e,t)=>`at ${e}, with its unit for ${t}`,returning:(e,t)=>`on the way back, for ${t}`,free:(e,t)=>`free, for ${t}`},pieceHere:e=>`with its unit for ${e}`,equipment:`Equipment`,equipmentHere:`Equipment here`,wantIt:`Waiting for one`,pieceShares:`Time of the pieces so far`,pieceShare:{held:`in use`,returning:`on the way back`,free:`free`},by:e=>`by ${e}`,clearedBy:e=>`cleared by ${e}`,byNumber:(e,t)=>`${String(e)} of ${t}`,or:` or `,nextAdvance:`The next part enters with the next takt.`,andMore:e=>`And ${String(e)} more.`,oneRun:e=>e===null?`one run`:`one run, seed ${String(e)}`,delivered:`delivered so far`,perHour:e=>`${e} per hour so far, in one run`,onTheLine:`units on the line`,brokenDown:`stations broken down`,stations:`Stations`,noErrorBar:`One run, so these numbers have no error bar. For one: taktsim run <model> --seed 1..20`,wholeLine:`Whole line`,working:e=>`${e} working`,since:(e,t)=>`${e}, for ${t}`,over:e=>`over ${e}`,workingOn:(e,t)=>`Working on ${e}, ${t} done.`,unit:`a unit`,variant:e=>`variant ${e}`,order:e=>`order ${e}`,unitsOf:(e,t)=>`${String(e)} of ${String(t)}`,nextToLeave:`In it, next to leave first`,byArrival:`In it, longest there first`,byPriority:`The one of the highest priority leaves next. Priorities are not shown.`,nothingInside:`Nothing at the moment.`,needs:e=>`On its trays, for one ${e}`,has:(e,t)=>`${String(e)}, needs ${String(t)}`,waitingInFront:`Waiting in front`,timeSoFar:`Time so far`,fromTheModel:`From the model`,kindsOfStop:`Its stops, from the model`,kindOfStop:(e,t,n)=>`${e?`planned`:`breakdown`}, after ${t}, takes ${n}`,stopAfter:{calendar_time:e=>`${e} by the calendar`,running_time:e=>`${e} while it works`,cycles:e=>e===`1`?`each cycle`:`${e} cycles`},takt:`Takt`,first:{title:`What to change first`,goal:(e,t)=>`For ${e?`more`:`less`} ${t}`,metrics:{throughput:`parts per hour`,delivered:`finished parts`,lead_time:`time from start to finish`,wip:`work in the line`,scrapped:`scrap`,oee:`OEE`},one:`The first brings most of all that was tried.`,several:e=>`One of ${String(e)} brings most, but they cannot be told apart. More runs would tell.`,none:`No change is shown to help.`,oneRun:`Nothing can be said from one run. Explain an experiment with --seed 1..20.`,notJudged:`No change is judged better than another.`,sameGain:`What gains here gains the same in every run, or is known from too few, so how sure it is cannot be said.`,step:e=>`Each is one small step, tried in ${e===1?`one run`:`${String(e)} runs`}. What it costs is not counted.`,fromTo:(e,t)=>`from ${e} to ${t}`,tenthLess:`10 % less`,stops:`Stops`,places:`Places`,triedHere:`Tried here, and what it gains`,shows:e=>e===1?`What the run shows of it`:`What ${String(e)} runs show of it`,evidence:{stop_share:`stopped`,stops:`number of stops`,setup_share:`changing over`,setups:`number of changeovers`,scrap:`scrap`,rework:`rework`},worse:e=>`${e}, worse`,noDifference:`no difference`,mayBeChance:e=>`${e}, may be chance`,unjudged:e=>`${e}, not judged`,failed:`its run failed`,noValue:`no value`},fit:{title:`Against the measured data`,otherLine:`The document is about another line than the one shown, so its values are not here. Compare or calibrate this line, and open its document.`,nothingHere:e=>`No measured value of ${e} was compared.`,simulated:`Simulated`,measured:`Measured`,gap:`Gap`,allowed:`Allowed gap`,ofMeasured:e=>`${e} of the measured value`,both:(e,t)=>`Simulated ${e}, measured ${t}`,verdicts:{differs:`doesn’t match`,not_judged:`couldn’t check`,cannot_tell_yet:`can’t tell yet`,agrees:`matches`},gapTooLarge:`gap over what is allowed`,reasons:{no_spread:`no spread to judge by: run more seeds, or compare more periods`,undefined_in_run:`the model has no value in some runs`,no_measured_value:`the data have no value in any period`,readings_fall_short:`the data stop too early or start too late`,too_few_readings:`too few readings`,too_few_runs:`too few runs of the model to judge by`,matching_entity:`the data have no row of its entity and signal`,matching_start:`the data are of another time than the run`,longer_run:`not finished before the run ends`,varying_times:`no spread to judge by: the model’s times never vary`},or:` or `,finished:e=>`order ${e} finished after`,data:(e,t)=>`data: ${e} ${t}`,parts:{held_out:(e,t)=>`Kept back from the fit, ${mw(e,t)}`,fitted:(e,t)=>`Fitted to, ${mw(e,t)}`,compared:(e,t)=>`Compared, ${mw(e,t)}`},misses:(e,t)=>`${String(e)} of ${String(t)} ${e===1?`doesn’t`:`don’t`} match`,calibration:{calibrated:`Calibrated: the fitted model matches the data on every value, also where the fit did not see them.`,partially_calibrated:`Partially calibrated: nothing in the data contradicts the fitted model, but they are too few to show that it matches on every value, so it can still be off.`,rejected:`Rejected: the fitted model does not match the data. Other numbers for the fitted values are not enough to explain what was measured.`,cannot_tell_yet:`Can’t tell yet: the data are too few to judge the fitted model on every value.`},rejectedLater:`Rejected: the model fits the periods it was fitted to, but not the later ones. Did something change at the plant in between?`,reachesLimit:`Partially calibrated: nothing in the data contradicts the fitted model, but a fitted value may lie beyond the limits it was given, so the model can still be off.`,atLimit:e=>`${e} stopped at the limit of \`within\`. Widen it if a larger change is plausible. Otherwise something is missing in the model.`,differ:(e,t)=>`The model does not match the data on ${String(e)} of ${pw(t,`value`)}.`,unchecked:(e,t)=>`${String(e)} of ${pw(t,`value`)} could not be checked.`,untold:(e,t)=>`Nothing in the data contradicts the model, but ${String(e)} of ${pw(t,`value`)} can’t be told yet.`,match:e=>`The model matches the data on ${e===1?`the one value`:`all ${String(e)} values`} checked.`,about:e=>`Simulated is ${e===1?`the value of one run`:`the average of ${String(e)} runs`}, not of the run shown here. A value doesn’t match if its gap is larger than allowed by more than chance explains.`,marked:`In the drawing ≠ marks where a value doesn’t match.`,doubts:e=>`The data may have gaps or mistakes that only the plant can judge (${String(e)}): taktsim check-data names each.`,madeWith:e=>`This was judged with taktsim ${e}, another version than the one that shows it.`},stops:{title:e=>`What each stop cost on ${e}`,delivered:`delivered so far this day`,made:(e,t)=>[e===null?`The data do not count what the line made.`:`The line made ${e} parts.`,...t===null?[]:[`With the same stops the model makes ${t}.`]].join(` `),missing:e=>`${e} parts are missing that no stop explains, more than usual. Look first for a stop that nobody wrote down, then for slower cycles and missing people.`,more:e=>`The line made ${e} parts more than the stops and a usual day explain. Look first for a stop that was shorter than written down.`,explained:(e,t)=>`These stops explain the day. Beside them the line made ${e} parts ${t?`more`:`less`} than usual, which may be chance.`,usually:(e,t)=>`Usually it makes ${e} ${t?`more`:`less`} than the model.`,cannotTell:{too_few_days:e=>`What the stops cost can’t be told yet: that needs at least 10 ordinary days before this one, and the data have ${String(e)}.`,differs:()=>`What the stops cost can’t be told: on the ordinary days before, the model does not match the line. Calibrate it first.`,not_shown_within:()=>`What the stops cost can’t be told yet: the ordinary days before are too few to show that the model matches the line.`,no_orders:()=>`The model has no order to work on this day: those released by then were complete before it. If the line had one, add it.`,no_count:()=>`Without a count of the parts nothing can be said of what is missing.`,max_seconds:()=>`The time ran out before the day was played. Give it more with --max-seconds.`},noAnswer:`What the stops cost can’t be told.`,none:`No stop is recorded in the working time of this day.`,fromBefore:(e,t,n)=>`At ${e}, ${t} began before this day, at ${n}, and went on into it. It is played, and is in neither the costs nor their sum.`,list:(e,t)=>`${pw(e,`stop`)}${t?`, and the parts each cost`:``}`,howTo:`Untick a stop to play the day without it. Click one to go to its station when it began.`,has:e=>`The day has stop ${String(e)}`,at:e=>e,notTried:`not tried`,whyNotTried:{max_stops:e=>`${pw(e,`stop`)} ${e===1?`was`:`were`} not tried, as the shortest. --max-stops tries more.`,max_seconds:e=>`${pw(e,`stop`)} ${e===1?`was`:`were`} not tried before the time ran out. --max-seconds gives more.`},refused:`The day stays as it was: taktsim did not take the change.`,ifWaiting:(e,t)=>`or ${e} if ${hw(t)} waited for its people`,trying:e=>`The day is shown without ${hw(e)}. What it makes more is being worked out…`,notKnown:e=>`The day is shown without ${hw(e)}. What it makes more could not be worked out.`,without:(e,t)=>`Without ${hw(e)} the day makes ${t} parts more.`,all:e=>`All stops together cost ${e} parts.`,hid:e=>`One by one they add up to ${e}: one stop hid behind another.`,wonTwice:e=>`One by one they add up to ${e}: without either of two stops the line wins the same parts.`,putAllBack:`All stops as they were`,tooHigh:e=>`What is shown here is one run. A cost is what the day makes more without the stop${e>1?`, on average over ${String(e)} runs`:``}, with all others as recorded. It is too high, because without it the line would have run longer and stopped more often.`,stillDrawn:e=>`Not every stop of this day is known: some at ${e} are drawn by chance, as on any other day.`,unused:e=>`The data of the day also have ${e}, which no check uses. If that is a reason for a stop, add it to the checks.`},orders:{title:`Orders at the end of the run`,wholeRun:`Over the whole run, not up to the moment shown. A click on a complete order goes to the moment its last part left the line.`,onTime:`On time`,inFull:`On time and in full`,ofDue:(e,t,n)=>`${String(e)} of ${String(t)} due (${n})`,noneDue:`None is due before the run ends.`,states:{late:e=>`Late (${String(e)})`,open:e=>`Still open (${String(e)})`,on_time:e=>`On time (${String(e)})`,not_due:e=>`Not due yet (${String(e)})`},lateBy:e=>`${e} late`,lateSoFar:e=>`${e} late so far`,earlyBy:e=>`${e} early`,justOnTime:`on time`,due:e=>`due ${e}`,complete:e=>`complete ${e}`,left:e=>`${e===1?`1 part`:`${String(e)} parts`} left, in the line or not yet released`,nothingLeft:`all its parts were scrapped`,scrapped:e=>e===1?`1 part scrapped`:`${String(e)} parts scrapped`},more:e=>`Show ${String(e)} more`,results:{title:`Results at the end of the run`,wholeRun:`Over the whole run, not up to the moment shown.`,after:(e,t,n)=>`From ${e} to ${t} of the run, not up to the moment shown. What came before is the warm-up, ${n}, and left out.`,foundInRun:`found in this run`,asStated:`as the model says`,tooShort:`The run is too short to show its warm-up, so these have no value.`,mayBeLonger:`The warm-up may be longer than the run could show: try a longer horizon.`,exact:`The model draws no random numbers, so every run gives these numbers.`,time:`Time from start to finish, on average`,timeTo:e=>`Time from start to finish at ${e}, on average`,stations:`OEE of each station`,factors:{availability:`availability`,performance:`performance`,quality:`quality`},noKind:`of no kind`,stops:`Its stops in the run, as a share of planned time`,lineStops:`What stopped the line, as a share of planned time`,all:`all together`,count:`number of stops`,average:`average length`,noValue:`no value`,noValueAs:e=>`no value: ${e}`,nothingToMeasure:`nothing happened that it could measure`,neverCame:`no value: it never came`,noneEnded:`no value: none ended in this time`,shifts:e=>`Shifts of ${e}`,inPart:e=>`${e}, in part`,metrics:{throughput:`parts per hour`,lead_time:`time from start to finish`,wip:`parts inside`,setup_share:`changing over`,stop_share:`stopped`,stops:`number of stops`,stop_length:`average length of a stop`},longestStop:`longest stop`,stoppedBy:e=>`stopped by ${e}`,statistics:{median:`median`,within:e=>`${e} % of parts within`,longest:`longest`,shortest:`shortest`},inside:(e,t)=>`${t}: leaves out ${e===1?`the 1 part`:`the ${String(e)} parts`} still inside at the end.`,unjudged:e=>`Quality leaves out the parts not yet inspected at the end: ${e}.`,ownAverage:e=>`No ideal cycle time is stated for ${e}. So performance is measured against the station’s own average time: about 100 % by construction, with no speed losses counted. State ideal_cycle_time to count them.`,notReported:(e,t)=>`Not reported: ${e}: ${t}.`,andOthers:(e,t)=>`${e} and ${String(t)} others`},scrapped:`scrapped so far`,parameters:{cycle_time:`Cycle time`,cycle_by:`Worked by`,inspection_time:`Inspection time`,inspect_by:`Inspected by`,load:`Loading`,unload:`Unloading`,interarrival:`Time between arrivals`,mtbf:`Time between failures`,mttr:`Repair time`,repair_by:`Repaired by`,people:`People`,walking_time:`Walk to a station`,missing:`Missing by chance`,count:`Pieces`,return_time:`Way back`,uses:`Uses while it works`,attaches:`Gives each unit`,releases:`Takes back`,setup:`Changeover`,capacity:`Units at once`,scrap_rate:`Scrap`,rework_rate:`Rework`},perVariant:`per variant`,range:(e,t)=>`${e} to ${t}`,rangeMostly:(e,t,n)=>`${e} to ${t}, mostly ${n}`,average:e=>`${e} on average`,inARow:e=>`${e} shifts in a row on average`,weibull:(e,t)=>`Weibull, scale ${e}, shape ${t}`,eventBefore:`To the event before; with Shift, to the stop before`,eventAfter:`To the event after; with Shift, to the stop after`,toStopBefore:`To the stop before`,toStopAfter:`To the stop after`,stopsAndWaits:`Stops and waits`,play:`Play`,pause:`Pause`,speed:`Speed`,time:`Time in the run`,toLight:`Light`,toDark:`Dark`,present:`Present`,leave:`Leave (Esc)`,otherLanguage:`DE`,otherLanguageName:`Sprache: Deutsch`,keys:`Keys and clicks`,close:`Close`,keyList:[[`Click`,`select a station or a buffer`],[`Double click, Enter`,`go to it`],[`Esc, empty floor`,`clear, then the whole line`],[`Drag what is selected`,`move it`],[`Drag, wheel, pinch`,`move and zoom`],[`Space`,`play or pause`],[`Arrow left, right`,`event before, event after`],[`Shift with an arrow`,`breakdown, changeover or planned stop before, after`],[`+ −`,`faster, slower`],[`Tab`,`next station`],[`Ctrl with an arrow`,`move what is selected`],[`Ctrl Z`,`take back a move`],[`F`,`whole line`],[`P`,`presentation`],[`?`,`this list`]],beforeMeasuring:`Measures for a minute how smooth this page is here.
Make the window as large as the screen, then keep your hands off.`,startMeasuring:`Measure`,measuring:(e,t)=>`Measuring: ${String(e)} of ${String(t)} done. Please leave the page alone.`,notMeasured:e=>`The measurement has failed. Please try again.
${e}`,copy:`Copy`,copied:`Copied`,movedBy:e=>`taktsim view focus has brought you to ${e}.`,goBack:`Back to where I was`,stay:`Stay here`,putBack:`Put it back`,putAllBack:`Put all back`,howToMove:`Drag it to move it.`,layoutNotRead:e=>`Where the stations stand is not read from ${e}: it does not load. Until it does, nothing can be moved.`,shapesNotRead:e=>`${e} does not load. You see the last shapes that did.`,notSaved:e=>`The move is not saved: ${e}`,layoutChanged:`The move is not saved: the file with the positions has changed meanwhile. You see the file.`,waitingForRun:`Waiting for the run…`,waitingForMoment:e=>`The run has not reached ${e} yet.`,runEnds:e=>`The run ends here, at ${e}.`,runEndsBeforeDay:e=>`The recording ended at ${e}, before this day, so the day can’t be shown. What its stops cost is known all the same.`,runEndsBefore:e=>`The run ends at ${e}, before the moment you wanted to see.`,warnings:e=>e===1?`1 warning about the model`:`${String(e)} warnings about the model`,doesNotLoad:e=>`${e} does not load.`,lastDrawing:`You see the last version that did.`,runStopped:(e,t)=>`The run of ${e} stopped at ${t}.`,cannotRun:e=>`${e} cannot be run.`,inLine:e=>`line ${String(e)}`,found:e=>`Found: ${e}.`,allowed:e=>`Allowed: ${e}.`,example:e=>`Example: ${e}`,atTime:e=>`At ${e} of the run.`,fix:e=>`Fix: ${e.join(`, then `)}`,set:(e,t)=>`set ${e} to ${t}`,remove:e=>`remove ${e}`,connected:e=>`follows ${e}`,unreadable:`this page cannot read what taktsim view sends: reload it`,serverGone:`taktsim view is no longer running`,notSeen:`changes to the file are not seen`,noWebGl:`This browser cannot draw the line: WebGL2 is switched off or not supported.`},_w=[1,10,60,600,3600],vw=new URLSearchParams(location.search).get(`measure`),yw=1e3,bw=1700,xw=5e3;function $(e){let t=document.getElementById(e);if(t===null)throw Error(`the page has no #${e}`);return t}var Sw=class{#e;#t;#n=$(`stage`);#r=$(`time`);#i=matchMedia(`(prefers-reduced-motion: reduce)`);#a=null;#o=new Ex;#s=null;#c=null;#l;#u;#d=n3;#f=null;#p=null;#m=this.#ge();#h=``;#g=new hy;#_=new hy;#v=new hy;#y=new WeakMap;#b=null;#x=null;#S=null;#C=null;#w=``;#T=``;#E=this.#he();#D=``;#O=`dark`;#k=1/0;#A=1/0;#j=-1;#M={x:0,z:0,zoom:20};#N={x:0,z:0,zoom:20};#P={x:0,z:0,zoom:20};#F=!1;#I={width:800,height:500};#L=0;#R=0;#z=0;#B=null;#V=new S5(x5(devicePixelRatio,!0));#H=vw===null?null:new te;#U=vw===`all`||vw===`edits`?this.#Se(vw===`edits`):null;#W=this.#U!==null;#G=null;#K=0;#q=0;#J=0;#Y=0;#X={camera:[0,0,1,1],middle:[0,0,1,1],selected:[0,0,0,0],options:[.1,0,0],halo:!0};constructor(e,t){this.#e=e,this.#u=new t5(t?null:n5,()=>{this.#oe(!0)}),this.#t=new i1($(`drawing`)),this.#Ie(),this.#Re(),document.addEventListener(`visibilitychange`,()=>{this.#R=0,this.#V.rest(),this.#we()}),$(`drawing`).addEventListener(`webglcontextrestored`,()=>{this.#we()}),this.#ie(),this.#ke(_C(`theme`)===`light`?`light`:`dark`),this.#je(60),this.#Ae(!1),$(`waiting`).textContent=e.waitingForRun,new ResizeObserver(()=>{this.#Te()}).observe(this.#n),new ResizeObserver(()=>{this.#a?.strip.change(this.#j),this.#we()}).observe(this.#r),requestAnimationFrame(e=>{this.#ue(e)})}start(e){let{build:t}=e;this.#l??=t,t===this.#l?(this.#o.begin(JSON.stringify(e),()=>new a9(e),performance.now()),this.#we()):location.reload()}block(e){this.#o.newest?.add(e),this.#we()}end(e,t){this.#o.finish(e);let{newest:n}=this.#o;if(n!==null&&t!==null&&!this.#y.has(n)){let e={results:function(e,t,n){let r=t.warm_up?.mser5,i=x0(t.warm_up?.length??`0s`),a=new Map(t.metrics.map(e=>[e.name,e])),o=(e,t={})=>o2(a.get(e),t)?.value??null,s=new Map,c=new Map,l=new Map;for(let{id:t,type:n,stops:r}of e.parts){if(a2.includes(n)){let e=a.get(`oee(${t})`),n=t=>o2(e,{factor:t})?.value??null,[r,i,o]=r2.map(n),c=o2(e,{factor:`performance`});s.set(t,{station:t,oee:n(`oee`),factors:{availability:r,performance:i,quality:o},ownAverage:c?.accuracy.some(({kind:e})=>e===`ideal_time_not_stated`)??!1,unjudged:s2(o2(e,{factor:`quality`}))})}let e=`stop_share(${t})`,u=r.map(({stop:e})=>e);o2(a.get(e),{stop:`(none)`})!==void 0&&u.push(Ey);let d=u.map(n=>{let[r,a]=[o(e,{stop:n}),o(`stops(${t})`,{stop:n})];return{name:n,share:r,count:a,average:o(`stop_length(${t})`,{stop:n,statistic:`mean`}),never:a===0&&(r??0)===0&&i===0}}),f=(a.get(e)?.values??[]).flatMap(({labels:e,value:t=null})=>e?.station===void 0?[]:[{name:e.station,share:t,count:void 0,average:void 0,never:!1}]),p=[...d,...f].sort((e,t)=>(t.share??-1)-(e.share??-1));if(p.length>1&&p.unshift({name:null,share:o(e),count:d.length>0?o(`stops(${t})`):void 0,average:void 0,never:!1}),p.length>0&&c.set(t,p),n===`Sink`){let e=o2(a.get(`lead_time(${t})`),{statistic:`mean`});l.set(t,{sink:t,average:e?.value??null,inside:s2(e)})}}let u=u2(t),d=new Map(t.metrics.map(({name:e,observables:t=[]})=>[e,t])),f=new Map;for(let{calendar:e,shift:n,date:r,whole:i,metrics:a,unreported:o}of t.shifts??[]){let t=u.map(({metric:e,labels:t})=>{let{resource:n,...r}=t??{},i=o2(a.find(({name:t})=>t===e),r)?.value,s=o.find(({observable:t})=>d.get(e)?.includes(t)===!0);return{value:i??null,reason:i===void 0?s?.reason??null:null}}),s=f.get(e)??[];s.push({shift:n,date:r,whole:i,cells:t}),f.set(e,s)}return{stretch:{from:i,to:n},warmUp:i===0?null:r===void 0?`stated`:r.deleted_batches===void 0?`not_found`:`found`,mayBeLonger:r?.at_search_limit??!1,exact:t.metrics.some(({values:e})=>e.some(({accuracy:e})=>e.some(({reason:e})=>e===`no_random_draws`))),oee:s,losses:c,leadTimes:l,columns:u,shifts:f,unreported:t.unreported??[]}}(n.model,t,n.end),orders:_8(n.document,t)};this.#y.set(n,e),this.#a?.recording===n&&this.#te(n,this.#a.panel)}this.#we()}errors(e,t){this.#o.report(e,t),this.#we()}warnings(e,t){this.#p={file:e,warnings:t},this.#we()}focus(e,t){this.#S={component:e,time:t},this.#we()}layout(e){this.#u.heard(e),this.#we()}shapes(e){let t=({shapes:e,stations:t,units:n,other_units:r})=>JSON.stringify([e,t,n,r]),n=this.#f;if(this.#f=e,this.#we(),n!==null&&t(e)===t(n))return;this.#d=new t3(e);let r=this.#a;r!==null&&(this.#oe(!0),this.#$(r))}explained(e){this.#Z(this.#g,e)}fit(e){this.#Z(this.#_,e)}day(e){e!==null&&this.#o.newest?.showFrom(e.begins),this.#Z(this.#v,e);let t=(e===null?null:ux(this.#e,e))??``,n=$(`heard`);n.textContent!==t&&(n.textContent=t)}#Z(e,t){let{newest:n}=this.#o;if(n===null||!e.tell(n,t))return;let r=this.#a;r?.recording===n&&(Object.assign(r,this.#ee(r.recording,r.layout)),this.#Oe(this.#j)),this.#we()}link(e){this.#s=e;let t=this.#a?.recording.file??``,n=this.#e,r=e===`lost`?t===``?n.serverGone:`${n.serverGone}: ${n.notSeen}`:e===`unreadable`?n.unreadable:t===``?``:n.connected(t);$(`link`).textContent=r,this.#re()}#Q(e){let{model:t}=e,n=this.#a,r=performance.now();this.#Y=r;let i=this.#T===this.#fe(),a=u6(t,this.#u.positions,this.#d),{left:o,right:s,back:c,front:l}=a.bounds,u=s-o+(l-c)*.4||1,d=t.parts.map(e=>{let t=n?.recording.model.byId.get(e.id);if(this.#i.matches||t!==void 0&&t.type===e.type)return-1/0;if(n!==null||e.type===`Line`)return r;let i=a.places[e.index];return r+100+(i.x-o+(l-i.z)*.4)/u*yw}),f=n?.recording.model.parts[this.#j]?.id;this.#a={recording:e,layout:a,born:d,scene:this.#$({recording:e,layout:a}),...this.#ee(e,a),strip:new TC(this.#r,$(`rows`),$(`tip`),e,a,n?.recording??null,r,this.#e)},this.#Oe((f===void 0?void 0:t.byId.get(f)?.index)??-1),$(`name`).textContent=t.name,document.title=`${t.name} · taktsim view`,this.#r.setAttribute(`aria-valuemin`,String(Math.round(e.from))),this.#r.setAttribute(`aria-valuemax`,String(Math.round(e.horizon))),this.#s!==null&&this.link(this.#s),n===null?(this.#A=r,this.#Ee(),Object.assign(this.#M,this.#N),this.#i.matches||(this.#M.zoom*=1.25,this.#k=r+bw)):this.#F||this.#Ee(),i&&(this.#T=this.#fe()),this.#we(3e3)}#$(e){let{model:t}=e.recording;e.recording.beatsOf(new Set(e.layout.places.flatMap(({shape:e},t)=>e===null?[]:[t])));let n=function(e,t){let n=e.parts.flatMap(e=>t.station(e)?.mesh??[]),r=new Map;for(let e of n)r.set(e,(r.get(e)??0)+1);let i=new Set(e.materials.flatMap(e=>t.unit(e)?.mesh??[])),a=Math.min(iC,e.parts.length*60);return _9(e.parts.length,n.length,[...[...r].map(([e,t])=>h9(e,t,!0)),...[...i].map(e=>h9(e,a,!1))])}(t,this.#d);return this.#t.use(n,gC(e.layout)),e.scene=new fC(t,e.layout,n,this.#d),e.scene}#ee(e,t){let n={select:e=>{this.#Oe(e)},goTo:e=>{this.#De(e)},seek:e=>{this.#o.play(!1),this.#Me(e)},canMove:t=>this.#u.open&&l6(e.model.parts[t]),moved:t=>{let{positions:n,open:r}=this.#u;return r?t<0?e.model.parts.some(({id:e})=>n.has(e)):n.has(e.model.parts[t].id):!1},putBack:t=>{let{parts:n}=e.model,r=t<0?n:[n[t]];this.#u.put(r.map(({id:e})=>e),null),this.#oe(!0)},strike:hx,wholeLine:()=>{this.#Oe(-1),this.#Ee()}},r=this.#g.of(e),i=this.#_.of(e),a=this.#v.of(e),o=new Map([...E2(i),..._y(r),...function(e){let t=new Map;for(let n of e?.document.stops??[])T8(n)>0&&!e.struck.includes(n.number)&&!t.has(n.station)&&t.set(n.station,E8(e,n));return t}(a)]),s=this.#a?.recording===e?this.#a.panel.folds:void 0,c=new Tx($(`panel`),e,this.#e,n,{explained:r,fit:i,day:a},s);return this.#te(e,c),{labels:new l8($(`labels`),e.model,t,this.#e,n,o),panel:c}}#te(e,t){let n=this.#y.get(e);n!==void 0&&this.#v.of(e)===null&&(n.orders!==null&&t.tellOrders(n.orders),t.tellResults(n.results))}#ne(e){this.#e=e,vC(`language`,e.language),document.documentElement.lang=e.language,this.#ie(),this.#D=``,this.#ke(this.#O),this.#s!==null&&this.link(this.#s);let t=this.#a;t!==null&&(Object.assign(t,this.#ee(t.recording,t.layout)),t.strip.speak(e),this.#Oe(this.#j),this.#re())}#re(){let{recording:e}=this.#a??{},t=e===void 0?``:this.#e.oneRun(e.seed);$(`run`).textContent=t;let n=this.#s===`connected`?``:$(`link`).textContent;$(`note`).textContent=[t,n].filter(e=>e!==``).join(`. `)}#ie(){let e=this.#e,t=(e,t,n=t)=>{$(e).textContent=t,$(e).setAttribute(`aria-label`,n)};t(`present`,e.present),t(`leave`,e.leave),t(`language`,e.otherLanguage,e.otherLanguageName),$(`help`).setAttribute(`aria-label`,e.keys),$(`help`).title=e.keys;for(let[t,n]of[[`back`,e.eventBefore],[`on`,e.eventAfter],[`stop-back`,e.toStopBefore],[`stop-on`,e.toStopAfter]])$(t).title=n,$(t).setAttribute(`aria-label`,n);$(`speeds`).setAttribute(`aria-label`,e.speed),this.#r.setAttribute(`aria-label`,e.time),$(`keys-title`).textContent=e.keys,$(`close`).textContent=e.close,$(`copy`).textContent=this.#W?this.#e.startMeasuring:this.#e.copy,$(`keys`).querySelector(`dl`).replaceChildren(...e.keyList.flatMap(([e,t])=>{let n=document.createElement(`dt`),r=document.createElement(`dd`);return n.textContent=e,r.textContent=t,[n,r]}))}#ae(e){document.body.classList.toggle(`presenting`,e),e?(this.#c=document.activeElement instanceof HTMLElement?document.activeElement:null,this.#c?.blur()):(this.#c?.focus(),this.#c=null),this.#F=!1,this.#z=0,this.#we()}#oe(e){this.#we();let t=this.#a;if(t===null)return;let{positions:n}=this.#u,r=this.#x,{model:i}=t.recording;Object.assign(t.layout,u6(i,r===null?n:new Map([...n,[r.id,r]]),this.#d)),this.#z=0,e&&(this.#t.light(gC(t.layout)),t.strip.change(this.#j),this.#F||this.#Ee())}#se(){let e=this.#a?.recording.model.parts[this.#j];return this.#u.open&&l6(e)?e:null}#ce(e){let t=this.#se();if(t===null)return!1;let n=this.#ze(e);if(n>=0)return n===t.index;let[r,i]=A(this.#M,this.#I,...e),[a,o,s,c]=this.#X.selected;return Math.abs(r-a)<s&&Math.abs(i-o)<c}#le(e,t){let n=this.#se();if(n===null)return;let{recording:r,layout:i}=this.#a;this.#F=!0,this.#u.put([n.id],function(e,t,n,r,i){let a=t.places[n],o=ob(e,t,n),[s,c]=[Math.round(a.x/rb),Math.round(a.z/rb)],l=1;for(;l<ab&&!o((s+r*l)*rb,(c+i*l)*rb);)l++;return{x:(s+r*l)*rb,y:(c+i*l)*rb}}(r.model,i,n.index,e,t)),this.#oe(!0)}#ue(e){let t=performance.now();requestAnimationFrame(e=>{this.#ue(e)});let n=this.#o.change(e);n!==null&&this.#Q(n),this.#de(),e>=this.#k&&(this.#k=1/0,this.#Ae(!0));for(let e=performance.now();performance.now()-e<4&&this.#o.newest?.survey()===!0;)this.#we(400);if(this.#Fe(),this.#a===null||!this.#o.playing&&e>this.#L){this.#_e(),this.#R=0,this.#V.rest();return}let r=this.#R,i=r===0?.016:(e-r)/1e3;this.#R=e,this.#o.advance(Math.min(.1,i)),this.#_e(),this.#q=0,this.picture(e,Math.min(.1,i));let a=performance.now()-t;r>0&&this.#be(e,e-r,a),this.#J=a-this.#q}#de(){let e=this.#a?.recording;if(this.#S===null||e===void 0||e!==this.#o.newest)return;let{component:t,time:n}=this.#S;this.#S=null;let r=performance.now()-this.#A<1e3&&this.#j<0&&!this.#F;(this.#o.movedOn||this.#T!==this.#fe())&&this.#pe(),this.#C??={selected:e.model.parts[this.#j]?.id,camera:{...this.#N},moved:this.#F};let i=n===null?``:ov(n,e.model.local,this.#e);this.#w=[t??``,i].filter(e=>e!==``).join(`, `),this.#k!==1/0&&this.#Ae(!0),this.#k=1/0,this.#o.point(n),this.#B=null,this.#z=0,this.#we();let a=t===null?void 0:e.model.byId.get(t);a!==void 0&&(this.#Oe(a.index),this.#De(a.index)),this.#T=this.#fe(),r&&this.#pe()}#fe(){return JSON.stringify([this.#a?.recording.model.parts[this.#j]?.id,this.#F?this.#N:null])}#pe(){this.#C=null,this.#o.left=null}#me(){let{selected:e,camera:t,moved:n}=this.#C;this.#C=null,this.#o.back(),this.#Oe(e===void 0?-1:this.#a?.recording.model.byId.get(e)?.index??-1),n?(this.#N={...t},this.#F=!0):this.#Ee()}#he(){let e=document.createElement(`p`),t=e=>{let t=document.createElement(`button`);return t.addEventListener(`click`,e),t};return e.className=`moving`,e.append(document.createElement(`span`),t(()=>{this.#me()}),t(()=>{this.#pe(),this.#we()})),e}#ge(){let e=document.createElement(`details`);return e.open=!0,e.append(document.createElement(`summary`)),e}#_e(){let e=[...function(e,t){let{problem:n,remark:r,shown:i,stale:a}=t,o=[],s=t=>ov(t.end,t.model?.local??[],e);if(n!==null){let{file:r,errors:c,ofRun:l}=n,u=l||c.some(({type:e})=>e!==void 0&&!/^(model|io)\./.test(e))?l&&i!==null&&t.newest.end>0?e.runStopped(r,s(t.newest)):e.cannotRun(r):e.doesNotLoad(r);o.push(a?`${u} ${e.lastDrawing}`:u);for(let t of c)o.push(...m8(e,r,t))}return i!==null&&r===`ends before`&&o.push(e.runEndsBefore(s(i))),i!==null&&r===`ends before day`&&o.push(e.runEndsBeforeDay(s(i))),i!==null&&r===`ends`&&n?.ofRun!==!0&&o.push(e.runEnds(s(i))),o}(this.#e,this.#o),...function(e,t){return t===null||t.errors.length===0?[]:[e.shapesNotRead(t.file),...t.errors.flatMap(n=>m8(e,t.file,n))]}(this.#e,this.#f),...g8(this.#e,this.#u)],t=function(e,t){if(t===null||t.warnings.length===0)return null;let{file:n,warnings:r}=t;return{title:e.warnings(r.length),lines:r.flatMap(t=>m8(e,n,t))}}(this.#e,this.#p),n=this.#o.playing?this.#e.pause:this.#e.play,r=[n,String(this.#o.stale),this.#C===null?``:this.#e.movedBy(this.#w),...e,JSON.stringify(t)].join(`
`);if(r===this.#D)return;this.#D=r,$(`play`).setAttribute(`aria-label`,n),$(`play`).title=n,$(`play`).replaceChildren(fy(this.#o.playing?`pause`:`play`)),this.#n.classList.toggle(`stale`,this.#o.stale);let i=$(`notice`),a=this.#E;[this.#e.movedBy(this.#w),this.#e.goBack,this.#e.stay].forEach((e,t)=>{a.children[t].textContent=e}),this.#C===null?a.remove():a.isConnected||i.prepend(a);for(let e of i.querySelectorAll(`:scope > p:not(.moving)`))e.remove();let o=e=>{let t=document.createElement(`p`);return t.textContent=e,t},s=this.#m;t===null?s.remove():s.isConnected||i.append(s);let c=e.map(o);t===null?i.append(...c):s.before(...c);let l=JSON.stringify(t);if(t!==null&&l!==this.#h){s.querySelector(`summary`).textContent=t.title;for(let e of s.querySelectorAll(`p`))e.remove();s.append(...t.lines.map(o))}this.#h=l,i.hidden=i.childElementCount===0,this.#a===null&&($(`waiting`).textContent=e.length>0?``:this.#e.waitingForRun)}picture(e,t){let n=this.#a;if(n===null)return;let{recording:r,layout:i,scene:a,labels:o,panel:s,strip:c,born:l}=n,u=this.#i.matches,d=this.#M,f=u?1:1-Math.exp(-t*9);for(let e of[`x`,`z`,`zoom`])d[e]+=(this.#N[e]-d[e])*f;this.#r.style.setProperty(`--played`,String(p1(r,this.#o.time)));let p=r.moment(this.#o.time);if(p!==this.#o.time&&(this.#we(400),p===this.#G))return;let m=r.at(p);$(`waiting`).textContent=m!==null||this.#o.problem!==null||f1(r)?``:this.#o.time>r.end?this.#e.waitingForMoment(ov(this.#o.time,r.model.local,this.#e)):this.#e.waitingForRun;let h=rw[this.#O],g={time:p,now:e,speed:this.#o.speed,paused:!this.#o.playing||this.#o.held,theme:h,calm:u,camera:d,size:this.#I,born:l};this.#G=m===null?null:p,a.build(m,g),this.#ye(i,h.floor);let _=performance.now();if(this.#t.draw(this.#X),this.#q=performance.now()-_,this.#P={...d},o.update(m,p,d,this.#I,this.#j,t=>e-l[t]>700)||this.#we(100),e-this.#z>(this.#o.playing&&this.#o.speed>=600?250:120)){this.#z=e,s.update(m,p),this.#ve(this.#o.time,r.model.local);for(let[e,t]of[[`stop-back`,-1],[`stop-on`,1]])$(e).setAttribute(`aria-disabled`,String(this.#Pe(r,p,t)===null));if(m!==null&&document.body.classList.contains(`presenting`)){let e=r.model.parts.filter(e=>e.type===`Sink`).reduce((e,t)=>e+e0(m.components[t.index],p),0),t=document.createElement(`b`);t.textContent=String(e),$(`count`).replaceChildren(t,` ${this.#e.delivered}`)}this.#r.setAttribute(`aria-valuenow`,String(Math.round(this.#o.time))),this.#r.setAttribute(`aria-valuetext`,ov(this.#o.time,r.model.local,this.#e))}c.update(e)}#ve(e,t){let n=w0(t,e),r=$(`since`);if(r.hidden=n===null,n===null){$(`clock`).textContent=nv(e);return}let i=document.createElement(`small`);i.textContent=iv(n,this.#e,!0),$(`clock`).replaceChildren(i,` ${av(n)}`),r.children[0].textContent=this.#e.sinceStart,r.children[1].textContent=nv(e-(this.#a?.recording.from??0)+1e-7),r.title=`--at ${(e=>`${String(Math.ceil(e*1e3-.001)/1e3)}s`)(e)}`}#ye(e,t){let n=this.#X,{width:r,height:i}=this.#I,[a,o]=D(this.#M.x,this.#M.z);n.camera=[a,o,2*this.#M.zoom/r,2*this.#M.zoom/i];let s=e.bounds;n.middle=[(s.left+s.right)/2,(s.back+s.front)/2,(s.right-s.left)/2+16,(s.front-s.back)/2+16];let c=e.places[this.#j],l=n.options[1];if(c===void 0)l=l<.01?0:l*.8;else{let e=.4+.56;n.selected=c.shape===null?[c.x,c.z,Math.max(c.left,c.right)+e,Math.max(c.back,c.front)+e]:[c.x+(c.right-c.left)/2,c.z+(c.front-c.back)/2,(c.left+c.right)/2+e,(c.back+c.front)/2+e],l+=(1-l)*.2}n.options=[t,l,+(this.#O===`light`)],n.halo=this.#V.step.halo}#be(e,t,n){let r=this.#o.newest?.complete!==!0&&e-this.#Y<xw?t:this.#J,i={passed:t,chip:this.#t.chip.read(),work:r};if(this.#V.drawn(i)&&this.#Te(),this.#H===null||(this.#H.add({...i,script:n}),this.#U?.add({...i,script:n}),e-this.#K<1e3))return;this.#K=e;let a=$(`measured`);if(a.hidden=!1,a.dataset.work=JSON.stringify({whole:this.#xe(),size:this.#I,...this.#t.work}),this.#U!==null||a.contains(getSelection()?.anchorNode??null)&&getSelection()?.isCollapsed===!1)return;let o=this.#H.lines(this.#t.work,this.#V.step,this.#I);a.querySelector(`pre`).textContent=o.join(`
`)}#xe(){let{newest:e}=this.#o;return e?.complete===!0&&e.overview.till>=e.end}#Se(e){let t=()=>this.#a?.recording.model.parts??[],n=this;return new ge({get name(){return n.#a?.recording.model.name??``},get stations(){return t().filter(h0).length},get units(){let e=n.#a?.recording.at(n.#o.time);return t().filter(({type:e})=>e!==`Source`&&e!==`Sink`).reduce((t,{index:r})=>t+E1(e.components[r],n.#o.time),0)},get whole(){return n.#xe()},get there(){return n.#G===n.#o.time&&n.#B===null},get time(){return n.#o.time},get playing(){return n.#o.playing},get goal(){return{...n.#N}},get camera(){return n.#P},get horizon(){return n.#a?.recording.horizon??0},get selected(){return n.#j},get places(){return n.#Ce()},get drawing(){let{ratio:e,halo:t}=n.#V.step,[r,i]=[n.#I.width,n.#I.height].map(Math.round);return`${String(r)} x ${String(i)} points at ${e.toFixed(2)}, halo ${t?`on`:`off`}`},get lowered(){let{step:e,best:t}=n.#V;return e===t?null:`${e.ratio.toFixed(2)} pixels a point${t.halo&&!e.halo?`, without the halo`:``}`}},e)}#Ce(){if(this.#a===null)return[];let{recording:e,layout:t}=this.#a,n=e.model.parts.filter(e=>h0(e)&&e.type!==`Line`&&!T3(e)),r=n.filter(l6),i=(r.length>0?r:n).map(({index:e})=>{let n=t.places[e],[r,i]=k(this.#M,this.#I,n.x,n.z,.8);return{station:e,x:r,y:i}}).filter(({x:e,y:t})=>e>0&&t>0&&e<this.#I.width&&t<this.#I.height);return[.5,.3,.7,.1,.9].flatMap(e=>i[Math.floor(i.length*e)]??[])}#we(e=1600){this.#L=Math.max(this.#L,performance.now()+e)}#Te(){let{width:e,height:t}=this.#n.getBoundingClientRect();this.#I={width:Math.max(50,e),height:Math.max(50,t)},this.#V.offer(x5(devicePixelRatio,this.#O===`dark`)),this.#t.resize(this.#I.width,this.#I.height,this.#V.step.ratio),this.#F||this.#Ee(),this.#a?.strip.change(this.#j),this.#we()}#Ee(){if(this.#a===null)return;let{places:e}=this.#a.layout,t={left:1/0,right:-1/0,low:1/0,high:-1/0},n=(e,n,r)=>{let[i,a]=D(e,n,r);t.left=Math.min(t.left,i),t.right=Math.max(t.right,i),t.low=Math.min(t.low,a),t.high=Math.max(t.high,a)};for(let t of e)n(t.x-t.left,t.z-t.back,Math.max(2.4,t.shape?.height??0)),n(t.x+t.right,t.z+t.front,0),n(t.x-t.left,t.z+t.front+1.2,0),n(t.x+t.right,t.z-t.back,1);let r=this.#I.width<600?14:36,i=Math.min(2*r+30,this.#I.height*.3),a=Math.min((this.#I.width-2*r)/(t.right-t.left),(this.#I.height-i)/(t.high-t.low),60),[o,s]=O((t.left+t.right)/2,(t.low+t.high)/2-8/a);this.#N={x:o,z:s,zoom:a},this.#F=!1,this.#we()}#De(e){let t=this.#a?.layout.places[e],n=this.#a?.recording.model.parts[e];if(t===void 0||n===void 0)return;let[r,i]=D(t.x,t.z,.8),[a,o]=O(r,i),s=n.type===`Line`||n.type===`Operator`||n.type===`Equipment`||C3(n)||t.shape!==null?Math.max(8.5,(t.left+t.right+t.back+t.front)*.9):8.5;this.#N={x:a,z:o,zoom:Math.min(this.#I.width/s,86)},this.#F=!0,this.#we()}#Oe(e){this.#j=e,this.#B=null,this.#a?.panel.show(e),this.#a?.strip.change(e),this.#z=0,document.body.classList.toggle(`selecting`,e>=0),this.#we()}#ke(e){this.#O=e,document.documentElement.dataset.taktsimTheme=e,$(`theme`).textContent=e===`dark`?this.#e.toLight:this.#e.toDark,this.#t.colours(rw[e]),this.#Te(),this.#a?.strip.change(this.#j),this.#we()}#Ae(e){this.#o.play(e),this.#B=null,this.#z=0,this.#we()}#je(e){this.#o.speed=e;for(let t of $(`speeds`).querySelectorAll(`button`))t.setAttribute(`aria-pressed`,String(t.value===String(e)));this.#we()}#Me(e){this.#o.seek(e),this.#B=null,this.#k=1/0,this.#z=0,this.#we()}#Ne(e,t){let n=this.#a?.recording;if(n===void 0)return;this.#o.play(!1),this.#k=1/0,this.#we();let{time:r}=this.#o;if(t){let t=this.#Pe(n,r,e);t!==null&&this.#Me(t)}else this.#B?.direction!==e&&(this.#B={search:m0(n,r,e,this.#j),direction:e}),this.#Fe()}#Pe({model:e,overview:t},n,r){let i=h0(e.parts[this.#j])?this.#j:-1;return function(e,t,n,r){let i=n>0?1:-1;for(let a=n>0?0:e.length-1;a>=0&&a<e.length;a+=i){let i=e[a];if((n>0?i.time>t+u0:i.time<t-u0)&&(r<0||i.component===r))return i.time}return null}(t.stops,n,r,i)}#Fe(){if(this.#B===null)return;let{search:e}=this.#B;for(let t=performance.now();performance.now()-t<8;){let{done:t,value:n}=e.next();if(t===!0){this.#B=null,n!==null&&this.#Me(n);return}}}#Ie(){let e=$(`copy`),t=$(`measured`);this.#U!==null&&(t.hidden=!1,t.querySelector(`pre`).textContent=this.#e.beforeMeasuring),e.addEventListener(`click`,()=>{if(this.#W){this.#W=!1,e.hidden=!0;let n=e=>{t.querySelector(`pre`).textContent=e};this.#U.run((e,t)=>{n(this.#e.measuring(e,t))}).then(t=>{n(function(e){let t=e=>e?`ok`:`MISSED`,n=[...e.machine,``,`Milliseconds: the middle one / 95 of 100 are below / 99 of 100 are below. "chip" is what the graphics chip worked.`],r=e.hidden;for(let{name:i,pictures:a,long:o,lowered:s}of e.phases){let e=a.map(e=>e.passed),c=a.flatMap(({chip:e})=>e===null?[]:[e]),l=L(e,.95)<=F.p95&&L(e,.99)<=F.p99,u=ae(e);r||=u>ie;let d=ae(o);n.push(`${i.padEnd(11)} ${P(e)}, longest ${oe(u)}: ${u>ie?`MEASURE AGAIN`:t(l)}; script ${P(a.map(e=>e.script))}${c.length===0?``:`, chip ${P(c)}`}; longest pause ${d===0?`under ${String(F.long)}`:oe(d)}: ${t(d<=F.long)}`+(s===null?``:`; THE PAGE HAS LOWERED ITS DRAWING to ${s}`))}let i=e.clicks.toSorted((e,t)=>t.took-e.took);return n.push(`${String(e.jumps.length)} jumps, to the right picture: middle ${oe(L(e.jumps,.5))}, slowest ${oe(L(e.jumps,1))} of ${String(F.jump)}: ${t(L(e.jumps,1)<=F.jump)}`,`${String(i.length)} clicks: middle ${oe(L(i.map(({took:e})=>e),.5))}, slowest ${i.slice(0,3).map(({name:e,took:t})=>Number.isFinite(t)?`${e} ${oe(t)}`:`${e} DID NOTHING`).join(`, `)} of ${String(F.click)}: ${t((i[0]?.took??1/0)<=F.click)}`,`drag and wheel seen in the next picture: ${t(e.nextPicture)}`,...function(e){if(e===null)return["edits of the model: not measured, that is only for `npm run measure`"];let t=e=>e?`ok`:`MISSED`,n=`${String(e.length)} of 3 edits`;if(e.length===0)return[`${n} of the model have arrived: MISSED`];let r=t=>e.map(e=>oe(e[t])).join(`, `);return[`${n} seen after ${r(`shown`)} of ${String(F.reload)}: `+t(e.length===3&&e.every(({shown:e})=>e<=F.reload)),`  at the moment that was watched after ${r(`moment`)}: `+(e.every(({together:e})=>e)?t(e.every(({moment:e})=>e<=F.reload)):`no target for a line this large or a run this long`),`  view and clock kept: ${t(e.every(({kept:e})=>e))}; whether something flickers is not measured`]}(e.reloads)),r&&n.push(`THE WINDOW WAS COVERED OR HIDDEN MEANWHILE, or the machine stood still: please measure again`),n}(t).join(`
`)),e.hidden=!1,e.textContent=this.#e.copy},t=>{n(this.#e.notMeasured(String(t))),this.#W=!0,e.hidden=!1})}else d8($(`measured`).querySelector(`pre`)).then(t=>{e.textContent=t?this.#e.copied:this.#e.copy,setTimeout(()=>e.textContent=this.#e.copy,2e3)})}),$(`play`).addEventListener(`click`,()=>{this.#k=1/0,this.#Ae(!this.#o.playing)});for(let[e,t,n]of[[`back`,-1,!1],[`on`,1,!1],[`stop-back`,-1,!0],[`stop-on`,1,!0]]){let r=$(e);r.append(fy(e)),r.addEventListener(`click`,e=>{this.#Ne(t,n||e.shiftKey)})}$(`theme`).addEventListener(`click`,()=>{this.#ke(this.#O===`dark`?`light`:`dark`),vC(`theme`,this.#O)}),$(`language`).addEventListener(`click`,()=>{this.#ne(this.#e.language===`en`?uw:gw)}),$(`present`).addEventListener(`click`,()=>{this.#ae(!0)}),$(`leave`).addEventListener(`click`,()=>{this.#ae(!1)});let n=$(`keys`);$(`help`).addEventListener(`click`,()=>{n.showModal()}),$(`close`).addEventListener(`click`,()=>{n.close()});let r=$(`speeds`);for(let e of _w){let t=document.createElement(`button`);t.value=String(e),t.textContent=`${String(e)}×`,t.addEventListener(`click`,()=>{this.#je(e)}),r.append(t)}let i=this.#r,a=e=>{let{left:t,width:n}=i.getBoundingClientRect(),r=this.#a?.recording;r!==void 0&&this.#Me(m1(r,(e.clientX-t)/n))};i.addEventListener(`pointerdown`,e=>{this.#o.held=!0,i.setPointerCapture(e.pointerId),a(e)}),i.addEventListener(`pointermove`,e=>{this.#o.held&&a(e);let{left:t,top:n}=i.getBoundingClientRect();this.#a?.strip.point(e.clientX-t,e.clientY-n)}),i.addEventListener(`pointerleave`,()=>{this.#a?.strip.leave()});for(let e of[`pointerup`,`pointercancel`])i.addEventListener(e,()=>{this.#o.held=!1,this.#we()});addEventListener(`keydown`,e=>{this.#Le(e)})}#Le(e){if($(`keys`).open)return;if(e.ctrlKey&&!e.altKey&&!e.metaKey){let t={ArrowRight:[1,0],ArrowLeft:[-1,0],ArrowUp:[0,-1],ArrowDown:[0,1]}[e.key];if(t!==void 0)this.#le(t[0],t[1]);else if(e.key.toLowerCase()===`z`&&!e.shiftKey&&this.#u.undo())this.#oe(!0);else return;e.preventDefault();return}if(e.ctrlKey||e.metaKey||e.altKey)return;let t=[`button`,`input`,`summary`].includes(e.target.localName),n=_w.findIndex(e=>e===this.#o.speed);switch(e.key){case` `:if(t)return;this.#k=1/0,this.#Ae(!this.#o.playing);break;case`ArrowRight`:this.#Ne(1,e.shiftKey);break;case`ArrowLeft`:this.#Ne(-1,e.shiftKey);break;case`+`:this.#je(_w[Math.min(_w.length-1,n+1)]);break;case`-`:this.#je(_w[Math.max(0,n-1)]);break;case`Enter`:if(t&&!e.target.matches(`.label.selected`)||this.#j<0)return;this.#De(this.#j);break;case`f`:case`F`:this.#Ee();break;case`p`:case`P`:if(e.repeat)break;this.#ae(!document.body.classList.contains(`presenting`));break;case`?`:$(`keys`).showModal();break;case`Escape`:this.#x===null?document.body.classList.contains(`presenting`)?this.#ae(!1):this.#j>=0?this.#Oe(-1):this.#Ee():(this.#b=null,this.#x=null,this.#oe(!0));break;default:return}e.preventDefault()}#Re(){let e=this.#n,t=new Map,n=0,r=0,i=t=>{let{left:n,top:r}=e.getBoundingClientRect();return[t.clientX-n,t.clientY-r]},a=e=>e.target instanceof Element&&e.target.closest(`.label, #measured`)!==null,o=()=>{this.#x!==null&&(this.#x=null,this.#oe(!0))};e.addEventListener(`pointerdown`,s=>{if(a(s))return;t.set(s.pointerId,i(s)),n=0,r=0;let c=this.#se();if(this.#b=null,t.size>1)o();else if(c!==null&&this.#ce(i(s))){let e=this.#a.layout.places[c.index],[t,n]=A(this.#M,this.#I,...i(s));this.#b={id:c.id,x:e.x-t,z:e.z-n}}e.setPointerCapture(s.pointerId)}),e.addEventListener(`pointermove`,o=>{let s=t.get(o.pointerId),c=i(o);if(s===void 0){let t=a(o)?-1:this.#ze(c);e.classList.toggle(`over`,t>=0),e.classList.toggle(`movable`,!a(o)&&this.#ce(c));return}let[l,u]=[c[0]-s[0],c[1]-s[1]];if((n+=Math.abs(l)+Math.abs(u))<5)return;t.set(o.pointerId,c),this.#F=!0,this.#we();let[d,f]=[...t.values()];if(d!==void 0&&f!==void 0){let e=Math.hypot(d[0]-f[0],d[1]-f[1]);r>0&&M(this.#N,this.#I,(d[0]+f[0])/2,(d[1]+f[1])/2,e/r),r=e}else if(this.#b!==null){let{recording:e,layout:t}=this.#a,n=e.model.byId.get(this.#b.id);if(n===void 0||!this.#u.open)return;let[r,i]=A(this.#M,this.#I,...c),a=function(e,t,n,r,i){let a=(e,t)=>{let n=Math.round(e/rb)*rb,r=rb;for(let i of t)Math.abs(i-e)<r&&(r=Math.abs(i-e),n=i);return Math.round(n*1e3)/1e3},o=e.parts.filter(e=>e.index!==n&&l6(e)&&!T3(e)).map(e=>t.places[e.index]),s={x:a(r,o.map(e=>e.x)),y:a(i,o.map(e=>e.z))},c=ob(e,t,n);if(c(s.x,s.y))return s;let l=ib(r,i,c);return l!==null&&([s.x,s.y]=l),s}(e.model,t,n.index,r+this.#b.x,i+this.#b.z);if(a.x===this.#x?.x&&a.y===this.#x.y)return;this.#x={id:n.id,...a},this.#oe(!1)}else e.classList.add(`dragging`),function(e,t,n,r){let[i,a]=D(e.x,e.z);[e.x,e.z]=O(i-t/r,a+n/r)}(this.#N,l,u,this.#M.zoom),this.#M.x=this.#N.x,this.#M.z=this.#N.z});let s=a=>{if(!t.delete(a.pointerId))return;e.classList.remove(`dragging`),r=0,this.#b=null;let o=this.#x;if(o!==null&&(this.#x=null,a.type===`pointerup`&&this.#u.put([o.id],{x:o.x,y:o.y}),this.#oe(!0)),n>=5||a.type!==`pointerup`)return;let s=this.#ze(i(a));s<0&&this.#j<0&&this.#Ee(),this.#Oe(s)};e.addEventListener(`pointerup`,s),e.addEventListener(`pointercancel`,s),e.addEventListener(`dblclick`,e=>{let t=a(e)?-1:this.#ze(i(e));t>=0&&this.#De(t)}),e.addEventListener(`wheel`,e=>{e.preventDefault();let[t,n]=i(e);M(this.#N,this.#I,t,n,Math.exp(-e.deltaY*(e.ctrlKey?.01:.0016))),this.#F=!0,this.#we()},{passive:!1})}#ze([e,t]){if(this.#a===null)return-1;let{zoom:n}=this.#M,r=-1,i=1/0,a=(a,o,s,c,l,u)=>{let[d,f]=k(this.#M,this.#I,o.x+s,o.z+c,l),p=Math.hypot(e-d,(t-f)*.9)/n;p<u&&p<i&&(i=p,r=a.index)};for(let n of this.#a.recording.model.parts){if(n.type===`Line`)continue;let o=this.#a.layout.places[n.index];if(o.shape!==null){let a=c6(o,...A(this.#M,this.#I,e,t));a!==null&&.4-a*1e-4<i&&(i=.4-a*1e-4,r=n.index);continue}if(!C3(n)){a(n,o,0,0,.8,1.55);continue}let s=o.turned?o.front:o.right;for(let e=-s+.4;e<=s;e+=.8)a(n,o,o.turned?0:e,o.turned?e:0,.1,.6)}return r}},Cw=class{#e=[];#t=0;#n=-1;#r;constructor(e){this.#r=e}push(e){for(this.#e.push(e),this.#t+=e.length;;){if(this.#n<0){if(this.#t<4)return;let e=this.#i(4);this.#n=new DataView(e.buffer,e.byteOffset,4).getUint32(0,!0)}if(this.#t<this.#n)return;let e=this.#i(this.#n);this.#n=-1,e.length>0&&this.#r(e[0],e.subarray(1))}}#i(e){let t=new Uint8Array(e),n=0;for(;n<e;){let r=this.#e[0],i=Math.min(r.length,e-n);t.set(r.subarray(0,i),n),n+=i,i===r.length?this.#e.shift():this.#e[0]=r.subarray(i)}return this.#t-=e,t}};function ww(e){let t=e=>JSON.parse(new TextDecoder().decode(e)),n=new Set;return(r,i)=>{if((r===1||r===2)&&(n.delete(8)&&e.explained(null),n.delete(10)&&e.fit(null),n.delete(11)&&e.day(null)),r===0?n.add(8).add(10).add(11):n.delete(r),r===0)e.start(t(i));else if(r===1)e.block(i);else if(r===2){let{errors:n=[],result:r=null}=t(i);e.end(n,r)}else if(r===3){let{file:n,errors:r}=t(i);e.errors(n,r)}else if(r===5)e.layout(t(i));else if(r===7)e.shapes(t(i));else if(r===8)e.explained(t(i));else if(r===10)e.fit(t(i));else if(r===11)e.day(t(i));else if(r===9){let{file:n,warnings:r}=t(i);e.warnings(n,r)}else if(r===6){let{component:n,time:r}=t(i);e.focus(n,r)}}}var Tw=`hidden`,Ew=e=>new Promise(t=>{let n=()=>{e.hidden||(e.removeEventListener(`visibilitychange`,n),t())};e.addEventListener(`visibilitychange`,n),n()});document.getElementById(`mark`)?.replaceChildren(...Array.from(`1111011001100210`,(e,t)=>{let n=document.createElementNS(`http://www.w3.org/2000/svg`,`rect`),r={x:t%4*26,y:Math.floor(t/4)*26,width:22,height:22};for(let[e,t]of Object.entries(r))n.setAttribute(e,String(t));return n.setAttribute(`class`,[`unlit`,`lit`,`fires`][Number(e)]),n}));var eT=function(e){let t=_C(`language`);return t===`de`||t===`en`?t:/^de\b/i.test(e)?`de`:`en`}(navigator.language)===`de`?uw:gw;if(document.documentElement.lang=eT.language,document.createElement(`canvas`).getContext(`webgl2`)===null)document.body.classList.add(`bare`),document.getElementById(`waiting`).textContent=eT.noWebGl;else{let e=document.getElementById(`recording`),t=new Sw(eT,e!==null);e===null?async function(e,t,n=document){for(;;){await Ew(n);let r=new AbortController,i,a=()=>{clearTimeout(i),n.hidden&&(i=setTimeout(()=>{r.abort(Tw)},1e3))};n.addEventListener(`visibilitychange`,a);let o=()=>setTimeout(()=>{r.abort()},15e3),s=o(),c=!1;try{let n=await fetch(e,{signal:r.signal,cache:`no-store`});if(!n.ok||n.body===null)throw Error(`answer ${String(n.status)}`);let i=new Cw(ww(t)),a=n.body.getReader();for(t.link(`connected`);;){let{done:e,value:t}=await a.read();if(e)break;clearTimeout(s),s=o(),c=!0,i.push(t),c=!1}}catch(e){r.signal.reason!==Tw&&console.warn(`taktsim view:`,e)}finally{clearTimeout(s),clearTimeout(i),n.removeEventListener(`visibilitychange`,a),r.abort()}if(c){t.link(`unreadable`);return}r.signal.reason!==Tw&&(t.link(`lost`),await new Promise(e=>setTimeout(e,2e3)))}}(`recording`,t):async function(e,t){t.link(`connected`);try{let n=new Cw(ww(t));for(let t=0;t<e.length;t+=4194304){t>0&&await new Promise(e=>setTimeout(e));let r=atob(e.slice(t,t+4194304));n.push(Uint8Array.from(r,e=>e.charCodeAt(0)))}}catch(e){console.warn(`taktsim view:`,e),t.link(`unreadable`)}}(e.textContent,t)}