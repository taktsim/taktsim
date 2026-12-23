// Where the view stands: an isometric look at a point of the floor.
import { DOWN, SIDE, UP } from './shaders.ts';

/** The point of the floor in the middle of the picture, and the pixels per world unit. */
export interface Camera {
  x: number;
  z: number;
  zoom: number;
}

export interface Size {
  width: number;
  height: number;
}

/** A point of the world in the picture's own units: to the right, and up. */
export const project = (x: number, z: number, y = 0): [right: number, up: number] => [
  (x - z) * SIDE,
  y * UP - (x + z) * DOWN,
];

/** The point of the floor that `project` puts there. */
export function unproject(right: number, up: number): [x: number, z: number] {
  const a = right / SIDE;
  const b = -up / DOWN;
  return [(a + b) / 2, (b - a) / 2];
}

/** A point of the world in pixels of the drawing, from its top left. */
export function toPixels(camera: Camera, size: Size, x: number, z: number, y = 0): [number, number] {
  const [right, up] = project(x, z, y);
  const [middleRight, middleUp] = project(camera.x, camera.z);
  return [size.width / 2 + (right - middleRight) * camera.zoom, size.height / 2 - (up - middleUp) * camera.zoom];
}

/** The point of the floor under a pixel. */
export function toFloor(camera: Camera, size: Size, x: number, y: number): [x: number, z: number] {
  const [right, up] = project(camera.x, camera.z);
  return unproject(right + (x - size.width / 2) / camera.zoom, up - (y - size.height / 2) / camera.zoom);
}

/** Moves the camera so that the floor follows a hand that moved by so many pixels. */
export function drag(camera: Camera, dx: number, dy: number, zoom: number): void {
  const [right, up] = project(camera.x, camera.z);
  [camera.x, camera.z] = unproject(right - dx / zoom, up + dy / zoom);
}

export const NEAREST = 160;
export const FARTHEST = 0.2;

/** Zooms around a pixel, which keeps its place in the world. */
export function zoomAt(camera: Camera, size: Size, x: number, y: number, factor: number): void {
  const zoom = Math.min(NEAREST, Math.max(FARTHEST, camera.zoom * factor));
  const [right, up] = project(camera.x, camera.z);
  const k = 1 / camera.zoom - 1 / zoom;
  [camera.x, camera.z] = unproject(right + (x - size.width / 2) * k, up - (y - size.height / 2) * k);
  camera.zoom = zoom;
}
