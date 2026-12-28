/** Stand-ins for the media classes that the test environment lacks. */
export class FakeTrack extends EventTarget {
  isStopped = false
  constructor(readonly kind: 'video' | 'audio') {
    super()
  }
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
