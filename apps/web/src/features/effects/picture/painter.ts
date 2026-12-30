import type { PictureSettings } from '../settings'
import type { Step } from './pace'
import { BLUR, CUT, FINISH, SOFTEN, VERTEX } from './shaders'

export type Canvas = HTMLCanvasElement | OffscreenCanvas
export type Picture = VideoFrame | HTMLVideoElement

const MIN_WIDTH = 640

/** Warmth, saturation, contrast, fading. */
const LOOKS: Record<PictureSettings['filter'], number[]> = {
  none: [0, 1, 1, 0],
  warm: [0.045, 1.08, 1.02, 0.2],
  cool: [-0.04, 0.92, 1.03, 0.1],
  film: [0.02, 0.8, 1.08, 1],
  vivid: [0, 1.35, 1.08, 0],
  mono: [0, 0, 1.1, 0.2],
}
const MODES = { none: 0, blur: 1, gradient: 2, image: 3 }

/** What to draw behind the person. The gradient replaces a missing image, because the room must not show. */
export const chooseMode = (
  background: PictureSettings['background'],
  hasImage: boolean,
) => MODES[background === 'image' && !hasImage ? 'gradient' : background]

/** The size of the output; encoders want even numbers. */
export function outputSize(width: number, height: number, isSmall: boolean) {
  const scale = isSmall ? Math.min(1, Math.max(0.5, MIN_WIDTH / width)) : 1
  if (scale === 1) return { width, height }
  const even = (length: number) => Math.round((length * scale) / 2) * 2
  return { width: even(width), height: even(height) }
}

interface Target {
  texture: WebGLTexture
  frame: WebGLFramebuffer
  width: number
  height: number
}

/** Draws pictures with effects into the canvas. Throws when WebGL 2 is missing or its context is lost. */
export function createPainter(canvas: Canvas) {
  const gl = canvas.getContext('webgl2', {
    alpha: false,
    antialias: false,
  }) as WebGL2RenderingContext | null
  if (!gl) throw new Error('WebGL 2 is missing')

  function compile(program: WebGLProgram, type: number, text: string) {
    const shader = gl!.createShader(type)!
    gl!.shaderSource(shader, text)
    gl!.compileShader(shader)
    gl!.attachShader(program, shader)
    return shader
  }
  function link(fragment: string) {
    const program = gl!.createProgram()
    const shaders = [
      compile(program, gl!.VERTEX_SHADER, VERTEX),
      compile(program, gl!.FRAGMENT_SHADER, fragment),
    ]
    gl!.linkProgram(program)
    if (!gl!.getProgramParameter(program, gl!.LINK_STATUS))
      throw new Error(
        `Shader: ${[program && gl!.getProgramInfoLog(program), ...shaders.map((s) => gl!.getShaderInfoLog(s))].join(' ')}`,
      )
    const places = new Map<string, WebGLUniformLocation | null>()
    return {
      program,
      place(name: string) {
        if (!places.has(name))
          places.set(name, gl!.getUniformLocation(program, name))
        return places.get(name)!
      },
    }
  }
  function createTexture() {
    const texture = gl!.createTexture()
    gl!.bindTexture(gl!.TEXTURE_2D, texture)
    for (const name of [gl!.TEXTURE_MIN_FILTER, gl!.TEXTURE_MAG_FILTER])
      gl!.texParameteri(gl!.TEXTURE_2D, name, gl!.LINEAR)
    for (const name of [gl!.TEXTURE_WRAP_S, gl!.TEXTURE_WRAP_T])
      gl!.texParameteri(gl!.TEXTURE_2D, name, gl!.CLAMP_TO_EDGE)
    return texture
  }
  const createTarget = (): Target => ({
    texture: createTexture(),
    frame: gl.createFramebuffer(),
    width: 0,
    height: 0,
  })

  const soften = link(SOFTEN)
  const cut = link(CUT)
  const blur = link(BLUR)
  const finish = link(FINISH)
  const camera = createTexture()
  const mask = createTexture()
  const image = createTexture()
  const skin = [createTarget(), createTarget()] as const
  const room = [createTarget(), createTarget()] as const
  let maskBytes = new Uint8Array()
  /** Width by height; missing without an image. */
  let imageRatio: number | undefined
  gl.bindVertexArray(gl.createVertexArray())
  gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1)

  function resize(targets: readonly Target[], width: number, height: number) {
    for (const target of targets) {
      if (target.width === width && target.height === height) continue
      Object.assign(target, { width, height })
      gl!.bindTexture(gl!.TEXTURE_2D, target.texture)
      gl!.texImage2D(
        gl!.TEXTURE_2D,
        0,
        gl!.RGBA8,
        width,
        height,
        0,
        gl!.RGBA,
        gl!.UNSIGNED_BYTE,
        null,
      )
      gl!.bindFramebuffer(gl!.FRAMEBUFFER, target.frame)
      gl!.framebufferTexture2D(
        gl!.FRAMEBUFFER,
        gl!.COLOR_ATTACHMENT0,
        gl!.TEXTURE_2D,
        target.texture,
        0,
      )
    }
  }

  function run(
    { program, place }: ReturnType<typeof link>,
    to: Target | undefined,
    textures: Record<string, WebGLTexture>,
    values: Record<string, number | number[]>,
  ) {
    // biome-ignore lint/correctness/useHookAtTopLevel: a method of WebGL
    gl!.useProgram(program)
    gl!.bindFramebuffer(gl!.FRAMEBUFFER, to?.frame ?? null)
    gl!.viewport(0, 0, to?.width ?? canvas.width, to?.height ?? canvas.height)
    gl!.uniform1f(place('flip'), to ? 1 : -1)
    for (const [i, [name, texture]] of Object.entries(textures).entries()) {
      gl!.activeTexture(gl!.TEXTURE0 + i)
      gl!.bindTexture(gl!.TEXTURE_2D, texture)
      gl!.uniform1i(place(name), i)
    }
    for (const [name, value] of Object.entries(values)) {
      if (typeof value === 'number') gl!.uniform1f(place(name), value)
      else if (value.length === 2) gl!.uniform2fv(place(name), value)
      else gl!.uniform4fv(place(name), value)
    }
    gl!.drawArrays(gl!.TRIANGLES, 0, 3)
    gl!.activeTexture(gl!.TEXTURE0)
  }

  /** Runs a one-directional shader on the first target, across and then down. */
  function runTwice(
    shader: ReturnType<typeof link>,
    [first, second]: readonly [Target, Target],
    from: WebGLTexture,
    radius: number,
  ) {
    const across = [radius / first.width, 0]
    const down = [0, radius / first.height]
    run(shader, second, { source: from }, { stride: across })
    run(shader, first, { source: second.texture }, { stride: down })
  }

  return {
    /** Without an image, the gradient replaces it. */
    setImage(bitmap?: ImageBitmap) {
      imageRatio = bitmap && bitmap.width / bitmap.height
      if (!bitmap) return
      gl.bindTexture(gl.TEXTURE_2D, image)
      gl.texImage2D(
        gl.TEXTURE_2D,
        0,
        gl.RGBA,
        gl.RGBA,
        gl.UNSIGNED_BYTE,
        bitmap,
      )
    },
    setMask(values: Float32Array, width: number, height: number) {
      if (maskBytes.length !== values.length)
        maskBytes = new Uint8Array(values.length)
      for (let i = 0; i < values.length; i++) maskBytes[i] = values[i]! * 255
      gl.bindTexture(gl.TEXTURE_2D, mask)
      gl.texImage2D(
        gl.TEXTURE_2D,
        0,
        gl.R8,
        width,
        height,
        0,
        gl.RED,
        gl.UNSIGNED_BYTE,
        maskBytes,
      )
    },
    draw(
      source: Picture,
      width: number,
      height: number,
      settings: PictureSettings,
      steps: ReadonlySet<Step>,
    ) {
      if (gl.isContextLost()) throw new Error('The WebGL context is lost')
      const output = outputSize(width, height, steps.has('smallOutput'))
      if (canvas.width !== output.width || canvas.height !== output.height)
        Object.assign(canvas, output)
      gl.bindTexture(gl.TEXTURE_2D, camera)
      gl.texImage2D(
        gl.TEXTURE_2D,
        0,
        gl.RGBA,
        gl.RGBA,
        gl.UNSIGNED_BYTE,
        source,
      )

      // Effects cover the same part of the view at every size
      const unit = Math.max(width, height) / 1280
      const scaled = (length: number, by: number) =>
        Math.max(1, Math.round(length / by))
      if (settings.smooth) {
        const by = steps.has('coarseSkin') ? 4 : 2
        resize(skin, scaled(width, by), scaled(height, by))
        runTwice(soften, skin, camera, (unit * 2.6) / by)
      }
      const mode = chooseMode(settings.background, !!imageRatio)
      if (mode === MODES.blur) {
        resize(room, scaled(width, 4), scaled(height, 4))
        run(cut, room[0], { source: camera, mask }, {})
        // Even the weakest blur hides the room
        const radius = (0.6 + 1.4 * settings.blur) * unit
        for (const growth of [1, 1.7, 2.6])
          runTwice(blur, room, room[0].texture, radius * growth)
      }

      const ratio = width / height
      const fit = imageRatio ?? 1
      run(
        finish,
        undefined,
        {
          source: camera,
          soft: settings.smooth ? skin[0].texture : camera,
          mask,
          room: room[0].texture,
          image,
        },
        {
          background: mode,
          smoothing: settings.smooth,
          brightening: settings.brighten,
          strength: settings.strength,
          look: LOOKS[settings.filter],
          cover: ratio > fit ? [1, fit / ratio] : [ratio / fit, 1],
        },
      )
      // Waits for the graphics card, so that the measured time is true and pictures do not pile up
      gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4))
    },
    close: () => gl.getExtension('WEBGL_lose_context')?.loseContext(),
  }
}
