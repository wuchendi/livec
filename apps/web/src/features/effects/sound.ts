import type { SoundSettings } from './settings'

export interface SoundEffects {
  readonly track: MediaStreamTrack
  change(settings: SoundSettings): void
  stop(): void
}

/** How long the first output waits for the browser to start the processing. */
const START_MS = 1000
/** Time constant of all changes, short enough to feel immediate and without clicks. */
const FADE_S = 0.02

/** Noise suppression is that of the browser, so it is chosen when the microphone opens. */
export const microphoneConstraints = ({
  denoise,
}: SoundSettings): MediaTrackConstraints => ({
  echoCancellation: true,
  noiseSuppression: denoise,
})

/**
 * Expects a microphone that was opened with `microphoneConstraints` of the same settings. To mute,
 * disable the output track; that carries over to the next one.
 */
export async function startSound(
  microphone: MediaStreamTrack,
  settings: SoundSettings,
  onChange: (track: MediaStreamTrack) => void,
): Promise<SoundEffects> {
  let input = microphone
  let track = microphone
  let chain: Chain | undefined
  let silence: MediaStreamTrack | undefined
  let { denoise } = settings
  let isStarted = false
  let isBusy = false
  let isStopped = false

  /** Without a chain, only volume 0 can be obeyed. */
  const unprocessed = () =>
    settings.volume ? input : (silence ??= createSilence(microphone))

  function report() {
    const next = chain?.isRunning() ? chain.track : unprocessed()
    if (isStopped || next === track) return
    if (next === input) {
      input.enabled &&= track.enabled
    } else {
      next.enabled = track.enabled
      input.enabled = true
    }
    track = next
    if (isStarted) onChange(track)
  }

  async function suppressNoise() {
    const constraints = microphoneConstraints(settings)
    await input
      .applyConstraints({ ...input.getConstraints(), ...constraints })
      .catch(() => {})
    const { noiseSuppression = denoise, deviceId } = input.getSettings()
    if (isStopped || noiseSuppression === denoise) return
    // Without `exact` the browser gives the sound of the open device again
    const stream = await navigator.mediaDevices
      .getUserMedia({
        audio: {
          ...constraints,
          deviceId: { exact: deviceId },
          noiseSuppression: { exact: denoise },
        },
      })
      .catch(() => null)
    const next = stream?.getAudioTracks()[0]
    if (!next) return
    if (isStopped) return next.stop()
    const old = input
    next.enabled = old.enabled
    input = next
    try {
      chain?.connect(input)
    } catch {
      // Replaced by a new one, if it is still needed
      chain?.close()
      chain = undefined
    }
    report()
    if (old !== microphone) old.stop()
  }

  async function apply() {
    if (settings.denoise !== denoise) {
      denoise = settings.denoise
      await suppressNoise()
      if (isStopped) return
    }
    if (settings.enhance || settings.volume !== 1) {
      if (chain) {
        chain.change(settings)
        return report()
      }
      try {
        chain = createChain(input, settings, report)
      } catch {
        return report()
      }
      report()
      await chain.started
      report()
    } else {
      const old = chain
      chain = undefined
      report()
      old?.close()
    }
  }

  /** One at a time, until the latest settings are applied. */
  async function update() {
    if (isBusy) return
    isBusy = true
    let applied: SoundSettings | undefined
    while (applied !== settings && !isStopped) {
      applied = settings
      await apply()
    }
    isBusy = false
  }

  await update()
  isStarted = true
  return {
    get track() {
      return track
    },
    change(next) {
      settings = next
      void update()
    },
    stop() {
      isStopped = true
      chain?.close()
      silence?.stop()
      if (input !== microphone) input.stop()
    },
  }
}

/** A disabled copy: unlike a stopped one, it keeps the sound of the receivers open. */
function createSilence(microphone: MediaStreamTrack) {
  const silence = microphone.clone()
  silence.enabled = false
  // Hides the real switch, so that muting is remembered and unmuting stays silent
  Object.defineProperty(silence, 'enabled', { value: true, writable: true })
  return silence
}

type Chain = ReturnType<typeof createChain>

function createChain(
  input: MediaStreamTrack,
  settings: SoundSettings,
  onState: () => void,
) {
  const context = new AudioContext()
  const close = () => {
    context.onstatechange = null
    void context.close()
  }
  try {
    const filter = (type: BiquadFilterType, frequency: number, gain = 0) =>
      new BiquadFilterNode(context, { type, frequency, gain })
    const compressor = (threshold: number, ratio: number, knee: number) =>
      new DynamicsCompressorNode(context, {
        threshold,
        ratio,
        knee,
        attack: 0.003,
        release: 0.2,
      })
    const gain = (gain: number) => new GainNode(context, { gain })

    // The plain and the enhanced voice run side by side, so that switching is a fade
    const plain = gain(settings.enhance ? 0 : 1)
    const enhanced = gain(settings.enhance ? 1 : 0)
    const volume = gain(settings.volume)
    const voice = filter('highpass', 90)
    voice
      .connect(filter('peaking', 250, -2.5))
      .connect(filter('peaking', 3200, 3.5))
      .connect(compressor(-24, 3, 30))
      .connect(enhanced)
      .connect(volume)
    const output = new MediaStreamAudioDestinationNode(context)
    plain
      .connect(volume)
      .connect(compressor(LIMIT_DB, LIMIT_RATIO, 0))
      .connect(gain(1 / LIMITER_GAIN))
      .connect(output)

    let source: MediaStreamAudioSourceNode | undefined
    const connect = (input: MediaStreamTrack) => {
      const next = new MediaStreamAudioSourceNode(context, {
        mediaStream: new MediaStream([input]),
      })
      source?.disconnect()
      next.connect(plain)
      next.connect(voice)
      source = next
    }
    connect(input)

    const resume = () => context.resume().catch(() => {})
    const fade = (node: GainNode, value: number) =>
      node.gain.setTargetAtTime(value, context.currentTime, FADE_S)
    const track = output.stream.getAudioTracks()[0]!
    context.onstatechange = onState
    return {
      track,
      /** Without a click of the user the browser may refuse to start it. */
      started: Promise.race([
        resume(),
        new Promise<void>((resolve) => setTimeout(resolve, START_MS)),
      ]),
      isRunning: () => context.state === 'running',
      connect,
      change(settings: SoundSettings) {
        if (context.state !== 'running') void resume()
        fade(plain, settings.enhance ? 0 : 1)
        fade(enhanced, settings.enhance ? 1 : 0)
        fade(volume, settings.volume)
      },
      close() {
        track.stop()
        close()
      },
    }
  } catch (error) {
    close()
    throw error
  }
}

const LIMIT_DB = -3
const LIMIT_RATIO = 20
/** Compressors of the browser make everything louder by this much; see "makeup gain" in the Web Audio API. */
const LIMITER_GAIN = 10 ** ((-LIMIT_DB * (1 - 1 / LIMIT_RATIO) * 0.6) / 20)
