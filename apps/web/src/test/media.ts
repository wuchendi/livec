import type {
  PictureEffects,
  PictureOutput,
  PictureState,
} from '@/features/effects/picture'
import type { PictureSettings } from '@/features/effects/settings'

/** Stand-ins for the media classes that the test environment lacks. */
export class FakeTrack extends EventTarget {
  isStopped = false
  muted = false
  private isEnabled = true
  constructor(
    readonly kind: 'video' | 'audio',
    private settings: MediaTrackSettings = {},
  ) {
    super()
  }
  get enabled() {
    return this.isEnabled
  }
  set enabled(isEnabled) {
    this.isEnabled = isEnabled
  }
  get readyState() {
    return this.isStopped ? 'ended' : 'live'
  }
  /** Tells whether sound comes out, also when `enabled` is hidden. */
  isSilent = () => !this.isEnabled || this.isStopped
  getSettings = () => this.settings
  getConstraints = (): MediaTrackConstraints => ({})
  applyConstraints = async (_: MediaTrackConstraints) => {}
  clone = () => new FakeTrack(this.kind, this.settings)
  stop() {
    this.isStopped = true
  }
}

export class FakeStream {
  constructor(private tracks: FakeTrack[] = []) {}
  getTracks = () => [...this.tracks]
  getVideoTracks = () => this.tracks.filter((t) => t.kind === 'video')
  getAudioTracks = () => this.tracks.filter((t) => t.kind === 'audio')
  addTrack = (track: FakeTrack) => {
    if (!this.tracks.includes(track)) this.tracks.push(track)
  }
  removeTrack = (track: FakeTrack) => {
    this.tracks = this.tracks.filter((t) => t !== track)
  }
}

export class FakeAudioNode {
  outputs: FakeAudioNode[] = []
  gain: { value: number; setTargetAtTime: (value: number) => void }
  constructor(
    readonly context: FakeAudioContext,
    readonly options: Record<string, unknown> = {},
  ) {
    const gain = {
      value: options.gain as number,
      setTargetAtTime: (value: number) => void (gain.value = value),
    }
    this.gain = gain
    context.nodes.push(this)
  }
  connect(output: FakeAudioNode) {
    this.outputs.push(output)
    return output
  }
  disconnect() {
    this.outputs = []
  }
}

/** The `state` that `resume` leads to can be chosen before. */
export class FakeAudioContext {
  static last: FakeAudioContext | undefined
  static next: AudioContextState = 'running'
  state: AudioContextState = 'suspended'
  currentTime = 0
  nodes: FakeAudioNode[] = []
  onstatechange: (() => void) | null = null
  constructor() {
    FakeAudioContext.last = this
  }
  become(state: AudioContextState) {
    this.state = state
    this.onstatechange?.()
  }
  resume() {
    if (FakeAudioContext.next !== 'running') return new Promise(() => {})
    this.become('running')
    return Promise.resolve()
  }
  close = async () => this.become('closed')
}

/** Stands in for the effects of one camera; tests decide which outputs come and when. */
export class FakePicture {
  static last: FakePicture | undefined
  settings: PictureSettings[]
  output: PictureOutput | undefined
  isStopped = false
  isReleased = false
  private resolve!: (effects: PictureEffects) => void
  private reject!: (reason: unknown) => void
  readonly started = new Promise<PictureEffects>((resolve, reject) => {
    this.resolve = resolve
    this.reject = reject
  })
  constructor(
    public camera: MediaStreamTrack,
    settings: PictureSettings,
    private onChange: (output: PictureOutput) => void,
    signal?: AbortSignal,
  ) {
    FakePicture.last = this
    this.settings = [settings]
    signal?.addEventListener('abort', () => {
      this.isStopped = true
      this.reject(signal.reason)
    })
    if (settings.filter === 'none' && settings.background === 'none')
      this.show(camera, 'plain')
  }
  /** Use it for `startPicture`. */
  static start = (...args: ConstructorParameters<typeof FakePicture>) =>
    new FakePicture(...args).started
  show(track: MediaStreamTrack, state: PictureState) {
    const isFirst = !this.output
    this.output = { track, state }
    if (isFirst) this.resolve(this as PictureEffects & this)
    else this.onChange(this.output)
  }
  change = (settings: PictureSettings) => void this.settings.push(settings)
  releaseCamera = async () => {
    this.isReleased = true
  }
  setCamera = (camera: MediaStreamTrack) => {
    this.camera = camera
    if (this.output?.state === 'plain') this.show(camera, 'plain')
  }
  stop = () => {
    this.isStopped = true
  }
}
