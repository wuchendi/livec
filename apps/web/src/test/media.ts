/** Stand-ins for the media classes that the test environment lacks. */
export class FakeTrack extends EventTarget {
  isStopped = false
  enabled = true
  constructor(
    readonly kind: 'video' | 'audio',
    private settings: MediaTrackSettings = {},
  ) {
    super()
  }
  getSettings = () => this.settings
  getConstraints = (): MediaTrackConstraints => ({})
  applyConstraints = async (_: MediaTrackConstraints) => {}
  stop() {
    this.isStopped = true
  }
}

export class FakeStream {
  constructor(private tracks: FakeTrack[] = []) {}
  getTracks = () => [...this.tracks]
  getVideoTracks = () => this.tracks.filter((t) => t.kind === 'video')
  getAudioTracks = () => this.tracks.filter((t) => t.kind === 'audio')
  addTrack = (track: FakeTrack) => void this.tracks.push(track)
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
