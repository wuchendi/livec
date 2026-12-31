import { beforeEach, expect, it, vi } from 'vitest'
import { loadSegmenter } from './segmenter'

const close = vi.fn()
const segmentForVideo = vi.fn()

vi.mock('@mediapipe/tasks-vision/vision_wasm_module_internal.js?url', () => ({
  default: 'data:text/javascript,export default 0',
}))
vi.mock('@mediapipe/tasks-vision/vision_wasm_module_internal.wasm?url', () => ({
  default: '',
}))
vi.mock('@mediapipe/tasks-vision', () => ({
  ImageSegmenter: {
    createFromOptions: async () => ({ close, segmentForVideo }),
  },
}))

const loseContext = vi.fn()
const contexts = {
  webgl2: { isContextLost: () => false, getExtension: () => ({ loseContext }) },
  '2d': { drawImage: () => {} },
}

beforeEach(() => {
  close.mockReset()
  loseContext.mockReset()
  segmentForVideo.mockReset()
  segmentForVideo.mockImplementation((_, __, give) =>
    give({
      confidenceMasks: [
        { width: 1, height: 1, getAsFloat32Array: () => new Float32Array(1) },
      ],
    }),
  )
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(
    ((kind: keyof typeof contexts) => contexts[kind]) as never,
  )
})
const fail = () => {
  throw new Error('broken')
}

it('closes the library', async () => {
  const segmenter = await loadSegmenter()
  segmenter.close()
  expect(close).toHaveBeenCalledTimes(1)
})

// Its closing would wait for the unfinished work in a loop and block the page for good
it('does not close the library after an error in it, but frees the graphics card', async () => {
  const segmenter = await loadSegmenter()
  segmentForVideo.mockImplementationOnce(fail)
  expect(() =>
    segmenter.segment(document.createElement('video'), 2, 1),
  ).toThrow('broken')
  segmenter.close()
  expect(close).not.toHaveBeenCalled()
  expect(loseContext).toHaveBeenCalledTimes(1)
})

it('goes on with the processor when the first picture fails on the graphics card', async () => {
  segmentForVideo.mockImplementationOnce(fail)
  const segmenter = await loadSegmenter()
  expect(close).not.toHaveBeenCalled()
  expect(loseContext).toHaveBeenCalledTimes(1)
  segmenter.close()
  expect(close).toHaveBeenCalledTimes(1)
})
