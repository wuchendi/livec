/** Keeps the timestamps of a camera. Those of the next camera are moved where they would go back, because encoders drop such pictures. */
export function createTimeline() {
  let last = -Infinity
  let shift = 0
  return (timestamp: number, isNewCamera: boolean) => {
    if (isNewCamera) shift = Math.max(0, last + 33_333 - timestamp)
    last = timestamp + shift
    return last
  }
}

/** Sends every picture of a camera through `draw`, until the camera ends. `waited` is how long the camera took to deliver it. Closes all pictures. */
export async function pump(
  reader: ReadableStreamDefaultReader<VideoFrame>,
  writer: WritableStreamDefaultWriter<VideoFrame>,
  draw: (picture: VideoFrame, waited: number) => VideoFrame | undefined,
  onWritten: () => void,
) {
  for (;;) {
    const began = performance.now()
    const { value } = await reader.read()
    const waited = performance.now() - began
    if (!value) return
    let drawn: VideoFrame | undefined
    try {
      drawn = draw(value, waited)
    } finally {
      value.close()
    }
    if (!drawn) continue
    try {
      await writer.write(drawn)
    } finally {
      drawn.close()
    }
    onWritten()
  }
}
