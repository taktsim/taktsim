// The only module that knows three.js (ADR-0062 §1): plain arrays in, a picture out.
import {
  AddEquation,
  AlwaysDepth,
  BufferAttribute,
  BufferGeometry,
  Camera,
  CustomBlending,
  DoubleSide,
  DynamicDrawUsage,
  FrontSide,
  GLSL3,
  InstancedBufferAttribute,
  InstancedBufferGeometry,
  LinearFilter,
  Mesh,
  NearestFilter,
  NoBlending,
  OneFactor,
  RawShaderMaterial,
  Scene,
  Vector2,
  Vector3,
  Vector4,
  WebGLRenderer,
  WebGLRenderTarget,
} from 'three';
import type { Material, Texture } from 'three';
import type { Batch, Batches, Copies } from './batch.ts';
import * as shaders from './shaders.ts';
import { ChipTimer } from './timer.ts';

export type Colour = readonly [number, number, number];

export interface FloorColours {
  readonly top: Colour;
  readonly front: Colour;
  readonly side: Colour;
  readonly ground: Colour;
  readonly ink: Colour;
  readonly acid: Colour;
}

/** The picture of the light on the floor: where it begins, its size in the world, and in steps. */
export interface LightMap {
  readonly x: number;
  readonly z: number;
  readonly width: number;
  readonly depth: number;
  readonly columns: number;
  readonly rows: number;
}

type Four = [number, number, number, number];

/** What a picture needs besides the boxes. */
export interface View {
  camera: Four;
  middle: Four;
  selected: Four;
  options: [number, number, number];
  halo: boolean;
}

/** What one picture cost: the same on every machine (ADR-0062 §6). */
export interface Work {
  calls: number;
  boxes: number;
  bytes: number;
  /** Of each pass, in their order. */
  pixels: number[];
}

const QUAD = new Float32Array([-1, -1, 1, -1, 1, 1, -1, 1]);
const QUAD_INDEX = new Uint16Array([0, 1, 2, 0, 2, 3]);

/** A box seen from one side only ever shows three faces. */
function visibleFaces(): { corners: Float32Array; faces: Float32Array; index: Uint16Array } {
  const h = 0.5;
  const faces: number[][][] = [
    [[-h, 1, -h], [-h, 1, h], [h, 1, h], [h, 1, -h]], // oxfmt-ignore
    [[-h, 0, h], [h, 0, h], [h, 1, h], [-h, 1, h]], // oxfmt-ignore
    [[h, 0, h], [h, 0, -h], [h, 1, -h], [h, 1, h]], // oxfmt-ignore
  ];
  return {
    corners: new Float32Array(faces.flat(2)),
    faces: new Float32Array(faces.flatMap((_, i) => [i, i, i, i])),
    index: new Uint16Array(faces.flatMap((_, i) => [0, 1, 2, 0, 2, 3].map((k) => i * 4 + k))),
  };
}

/** Boxes on the graphics chip: each picture sends only the part of the arrays that is used. */
class Instances {
  readonly geometry = new InstancedBufferGeometry();
  readonly #batch: Batch;
  readonly #attributes: [attribute: InstancedBufferAttribute, perBox: number][] = [];

  /** Of a box or a light, or of a shape's own triangles. */
  constructor(batch: Batch, copies?: Copies) {
    this.#batch = batch;
    if (copies !== undefined) {
      const { mesh: triangles, moments } = copies;
      for (const [name, each] of [
        ['corner', 3],
        ['normal', 3],
        ['inside', 4],
        ['look', 4],
        ['moves', 3],
      ] as const)
        this.geometry.setAttribute(name, new BufferAttribute(triangles[name], each));
      this.geometry.setIndex(new BufferAttribute(triangles.index, 1));
      if (moments !== null) {
        const { outs, glows, states } = moments;
        this.#add('out1', outs[0], 4, false);
        this.#add('out2', outs[1], 4, false);
        this.#add('glow1', glows[0], 4, true);
        this.#add('glow2', glows[1], 4, true);
        this.#add('state', new Uint8Array(states.buffer), 4, true);
      }
    } else if (batch.sizes === null) {
      this.geometry.setAttribute('corner', new BufferAttribute(QUAD, 2));
      this.geometry.setIndex(new BufferAttribute(QUAD_INDEX, 1));
    } else {
      const { corners, faces, index } = visibleFaces();
      this.geometry.setAttribute('corner', new BufferAttribute(corners, 3));
      this.geometry.setAttribute('face', new BufferAttribute(faces, 1));
      this.geometry.setIndex(new BufferAttribute(index, 1));
      this.#add('size', batch.sizes, 3, false);
    }
    if (batch.edges.length > 0) this.#add('edge', new Uint8Array(batch.edges.buffer), 4, true);
    this.#add('origin', batch.origins, 4, false);
    this.#add('light', new Uint8Array(batch.lights.buffer), 4, true);
  }

  #add(name: string, array: Float32Array | Uint8Array, perBox: number, normalized: boolean): void {
    const attribute = new InstancedBufferAttribute(array, perBox, normalized);
    attribute.setUsage(DynamicDrawUsage);
    this.geometry.setAttribute(name, attribute);
    this.#attributes.push([attribute, perBox]);
  }

  /** Marks what the next picture sends, and returns its bytes. */
  send(): number {
    const { count } = this.#batch;
    this.geometry.instanceCount = count;
    let bytes = 0;
    for (const [attribute, perBox] of this.#attributes) {
      attribute.clearUpdateRanges();
      if (count === 0) continue;
      attribute.addUpdateRange(0, count * perBox);
      attribute.needsUpdate = true;
      bytes += count * perBox * attribute.array.BYTES_PER_ELEMENT;
    }
    return bytes;
  }
}

interface Pass {
  readonly scene: Scene;
  readonly first: { value: Texture | null };
  readonly second: { value: Texture | null };
  readonly pixel: { value: Vector2 };
}

/** Sizes of the pictures the halo is made in, as parts of the whole; the last two are drawn on the way back. */
const HALO = [4, 8, 16, 32, 16, 8];

export class Drawing {
  readonly work: Work = { calls: 0, boxes: 0, bytes: 0, pixels: [] };
  readonly #renderer: WebGLRenderer;
  /** What the chip needs for a picture. */
  readonly chip: ChipTimer;
  readonly #camera = new Camera();
  readonly #uniforms = {
    camera: { value: new Vector4() },
    top: { value: new Vector3() },
    front: { value: new Vector3() },
    side: { value: new Vector3() },
    ground: { value: new Vector3() },
    ink: { value: new Vector3() },
    acid: { value: new Vector3() },
    hairline: { value: 1 },
    glowPass: { value: 0 },
    floorLight: { value: null as Texture | null },
    lightMap: { value: new Vector4() },
    middle: { value: new Vector4() },
    selected: { value: new Vector4() },
    options: { value: new Vector3() },
  };
  readonly #quad = new BufferGeometry();
  readonly #shrink: Pass[];
  readonly #grow: Pass[];
  readonly #halo: Pass;
  #targets: WebGLRenderTarget[] = [];
  #lightTarget: WebGLRenderTarget | null = null;
  #instances: Instances[] = [];
  #floor: Mesh | null = null;
  #main = new Scene();
  #lamps = new Scene();

  constructor(canvas: HTMLCanvasElement) {
    this.#renderer = new WebGLRenderer({ canvas, antialias: true, alpha: false, powerPreference: 'low-power' });
    this.#renderer.autoClear = false;
    this.#renderer.info.autoReset = false;
    this.#renderer.setPixelRatio(1);
    this.#clear();
    this.chip = new ChipTimer(this.#renderer.getContext() as WebGL2RenderingContext);
    // The colour to clear with is lost with the context, and three.js does not set it again.
    canvas.addEventListener('webglcontextrestored', () => {
      this.#clear();
      this.chip.again();
    });
    this.#quad.setAttribute('corner', new BufferAttribute(QUAD, 2));
    this.#quad.setIndex(new BufferAttribute(QUAD_INDEX, 1));
    this.#shrink = [0, 1, 2].map(() => this.#pass(shaders.shrink, false));
    this.#grow = [0, 1].map(() => this.#pass(shaders.grow, false));
    this.#halo = this.#pass(shaders.addHalo, true);
  }

  #clear(): void {
    this.#renderer.setClearColor(0x000000, 0);
  }

  /** The size of the drawing in points, and the pixels per point. */
  resize(width: number, height: number, ratio: number): void {
    const w = Math.max(1, Math.round(width * ratio));
    const h = Math.max(1, Math.round(height * ratio));
    this.#renderer.setSize(w, h, false);
    this.#uniforms.hairline.value = Math.max(1, ratio * 0.62);
    for (const target of this.#targets) target.dispose();
    this.#targets = HALO.map((part, i) => {
      const samples = i === 0 ? 4 : 0;
      const options = { samples, depthBuffer: i === 0, minFilter: LinearFilter, magFilter: LinearFilter };
      return new WebGLRenderTarget(Math.max(1, Math.ceil(w / part)), Math.max(1, Math.ceil(h / part)), options);
    });
    const link = (pass: Pass, first: number, second?: number): void => {
      const from = this.#targets[first]!;
      pass.first.value = from.texture;
      pass.second.value = second === undefined ? null : this.#targets[second]!.texture;
      pass.pixel.value.set(1 / from.width, 1 / from.height);
    };
    this.#shrink.forEach((pass, i) => {
      link(pass, i);
    });
    link(this.#grow[0]!, 3, 2);
    link(this.#grow[1]!, 4, 1);
    link(this.#halo, 5, 0);
  }

  /** Takes the arrays that `scene.ts` fills. Called again when the model changes. */
  use(batches: Batches, map: LightMap): void {
    for (const { geometry } of this.#instances) geometry.dispose();
    for (const scene of [this.#main, this.#lamps])
      scene.traverse((object) => {
        if (object instanceof Mesh) (object.material as Material).dispose();
      });
    const copies = batches.copies.map((each) => new Instances(each.batch, each));
    const standing = new Instances(batches.standing);
    const plates = new Instances(batches.plates);
    const boxes = new Instances(batches.boxes);
    const beams = new Instances(batches.beams);
    const lamps = new Instances(batches.lamps);
    this.#instances = [...copies, standing, plates, boxes, beams, lamps];
    const range = `#define depthRange ${((map.width + map.depth) * 4).toFixed(1)}\n`;
    const depth = { ...shaders.box, vertex: range + shaders.box.vertex };
    const shape = ({ mesh: { kinds, ways }, moments }: Copies): RawShaderMaterial => {
      const vertex = (moments === null ? '' : '#define STATION\n') + range + shaders.shape.vertex;
      const uniforms = { ...this.#uniforms, kinds: { value: kinds }, ways: { value: ways } };
      const material = this.#material({ ...shaders.shape, vertex }, uniforms, true, false);
      // What nobody sees of a shape is not drawn.
      material.side = FrontSide;
      return material;
    };
    const box = this.#material(depth, this.#uniforms, true, false);
    // A plate is drawn over all that stands, wherever it lies, and is where it lies for the units that come after.
    const plate = this.#material(depth, this.#uniforms, true, false);
    plate.depthFunc = AlwaysDepth;
    this.#floor = mesh(this.#quad, this.#material(shaders.floor, this.#uniforms, false, false), 0);
    this.#main = still(
      this.#floor,
      ...copies.map(({ geometry }, i) => mesh(geometry, shape(batches.copies[i]!), 1)),
      mesh(standing.geometry, box, 1),
      mesh(plates.geometry, plate, 2),
      mesh(boxes.geometry, box, 3),
      mesh(
        beams.geometry,
        this.#material({ ...depth, fragment: shaders.beam.fragment }, this.#uniforms, true, true),
        4,
      ),
    );
    this.#lamps = still(mesh(lamps.geometry, this.#material(shaders.lamp, this.#uniforms, false, true), 0));
    this.light(map);
  }

  /** Another piece of floor to be lit. */
  light(map: LightMap): void {
    this.#lightTarget?.dispose();
    this.#lightTarget = new WebGLRenderTarget(map.columns, map.rows, {
      depthBuffer: false,
      minFilter: NearestFilter,
      magFilter: NearestFilter,
    });
    this.#uniforms.floorLight.value = this.#lightTarget.texture;
    this.#uniforms.lightMap.value.set(map.x, map.z, map.width, map.depth);
  }

  colours(colours: FloorColours): void {
    for (const name of ['top', 'front', 'side', 'ground', 'ink', 'acid'] as const)
      this.#uniforms[name].value.set(...colours[name]);
  }

  draw(view: View): void {
    if (this.#lightTarget === null || this.#floor === null) return;
    const u = this.#uniforms;
    u.camera.value.set(...view.camera);
    u.middle.value.set(...view.middle);
    u.selected.value.set(...view.selected);
    u.options.value.set(...view.options);
    const { info } = this.#renderer;
    info.reset();
    this.work.bytes = this.#instances.reduce((sum, instances) => sum + instances.send(), 0);
    this.work.boxes = this.#instances.reduce((sum, instances) => sum + instances.geometry.instanceCount, 0);
    this.work.pixels = [];
    this.chip.begin();
    this.#render(this.#lamps, this.#lightTarget, true);
    u.glowPass.value = 0;
    this.#render(this.#main, null, true);
    if (view.halo) {
      const [quarter, ...rest] = this.#targets;
      u.glowPass.value = 1;
      this.#floor.visible = false;
      this.#render(this.#main, quarter!, true);
      this.#floor.visible = true;
      [...this.#shrink, ...this.#grow].forEach((pass, i) => {
        this.#render(pass.scene, rest[i]!, false);
      });
      this.#render(this.#halo.scene, null, false);
    }
    this.chip.end();
    this.work.calls = info.render.calls;
  }

  #render(scene: Scene, target: WebGLRenderTarget | null, clear: boolean): void {
    this.#renderer.setRenderTarget(target);
    if (clear) this.#renderer.clear();
    this.#renderer.render(scene, this.#camera);
    const { width, height } = target ?? this.#renderer.domElement;
    this.work.pixels.push(width * height);
  }

  #pass(shader: { vertex: string; fragment: string }, add: boolean): Pass {
    const uniforms = {
      first: { value: null as Texture | null },
      second: { value: null as Texture | null },
      pixel: { value: new Vector2() },
    };
    return { scene: still(mesh(this.#quad, this.#material(shader, uniforms, false, add), 0)), ...uniforms };
  }

  #material(
    shader: { vertex: string; fragment: string },
    uniforms: Record<string, { value: unknown }>,
    depth: boolean,
    add: boolean,
  ): RawShaderMaterial {
    return new RawShaderMaterial({
      glslVersion: GLSL3,
      vertexShader: shader.vertex,
      fragmentShader: shader.fragment,
      uniforms,
      depthTest: depth,
      depthWrite: depth && !add,
      side: DoubleSide,
      transparent: true,
      ...(add
        ? {
            blending: CustomBlending,
            blendEquation: AddEquation,
            blendSrc: OneFactor,
            blendDst: OneFactor,
            blendSrcAlpha: OneFactor,
            blendDstAlpha: OneFactor,
          }
        : { blending: NoBlending }),
    });
  }
}

function mesh(geometry: BufferGeometry, material: RawShaderMaterial, order: number): Mesh {
  const made = new Mesh(geometry, material);
  made.frustumCulled = false;
  made.renderOrder = order;
  return made;
}

/** A scene whose objects never move: the shaders place everything. */
function still(...meshes: Mesh[]): Scene {
  const scene = new Scene();
  scene.matrixWorldAutoUpdate = false;
  scene.add(...meshes);
  return scene;
}
