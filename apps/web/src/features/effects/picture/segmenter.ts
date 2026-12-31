import wasmLoader from '@mediapipe/tasks-vision/vision_wasm_module_internal.js?url'
import wasm from '@mediapipe/tasks-vision/vision_wasm_module_internal.wasm?url'
import type { Canvas, Picture } from './painter'
import model from './selfie_segmenter.tflite?url'

const WIDTH = 256

export interface Segmenter {
  /** How much each place belongs to a person, from 0 to 1. The caller may keep the values. */
  segment: (
    source: Picture,
    width: number,
    height: number,
  ) => { values: Float32Array; width: number; height: number }
  close: () => void
}

const createCanvas = (): Canvas =>
  typeof document === 'undefined'
    ? new OffscreenCanvas(1, 1)
    : document.createElement('canvas')

/** Finds people on the graphics card, or on the processor where that fails. */
export async function loadSegmenter(): Promise<Segmenter> {
  const [{ ImageSegmenter }, { default: factory }] = await Promise.all([
    import('@mediapipe/tasks-vision'),
    import(/* @vite-ignore */ wasmLoader),
  ])

  async function open(delegate: 'GPU' | 'CPU'): Promise<Segmenter> {
    const canvas = createCanvas()
    const input = createCanvas()
    const pen = input.getContext('2d') as
      | CanvasRenderingContext2D
      | OffscreenCanvasRenderingContext2D
    // The library forgets it after each use. Without a path it does not load the script itself, which works only outside of module workers
    Object.assign(globalThis, { ModuleFactory: factory })
    const segmenter = await ImageSegmenter.createFromOptions(
      { wasmLoaderPath: '', wasmBinaryPath: wasm },
      {
        baseOptions: { modelAssetPath: model, delegate },
        canvas,
        runningMode: 'VIDEO',
        outputConfidenceMasks: true,
        outputCategoryMask: false,
      },
    )
    let time = 0
    let isBroken = false

    function find() {
      if (canvas.getContext('webgl2')?.isContextLost())
        throw new Error('The segmenter lost its WebGL context')
      let found: ReturnType<Segmenter['segment']> | undefined
      time = Math.max(time + 1, performance.now())
      try {
        segmenter.segmentForVideo(input, time, ({ confidenceMasks }) => {
          const mask = confidenceMasks!.at(-1)!
          found = {
            values: mask.getAsFloat32Array().slice(),
            width: mask.width,
            height: mask.height,
          }
        })
      } catch (error) {
        isBroken = true
        throw error
      }
      if (!found) throw new Error('The segmenter gave no mask')
      return found
    }

    /** After an error in the library, its own closing waits in a loop for work that never ends, which blocks the page for good. */
    function close() {
      if (!isBroken) return segmenter.close()
      canvas
        .getContext('webgl2')
        ?.getExtension('WEBGL_lose_context')
        ?.loseContext()
    }

    try {
      // Some graphics cards fail only at the first picture
      input.width = input.height = WIDTH
      find()
    } catch (error) {
      close()
      throw error
    }
    return {
      segment(source, width, height) {
        const scaled = Math.max(1, Math.round((WIDTH * height) / width))
        if (input.height !== scaled) input.height = scaled
        pen.drawImage(source, 0, 0, WIDTH, scaled)
        return find()
      },
      close,
    }
  }

  return open('GPU').catch(() => open('CPU'))
}
