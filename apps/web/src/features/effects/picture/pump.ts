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

/** Sends every picture of a camera through `draw`, until the camera ends. Closes all pictures. */
export async function pump(
  reader: ReadableStreamDefaultReader<VideoFrame>,
  writer: WritableStreamDefaultWriter<VideoFrame>,
  draw: (picture: VideoFrame) => VideoFrame | undefined,
  onWritten: () => void,
) {
  for (;;) {
    const { value } = await reader.read()
    if (!value) return
    let drawn: VideoFrame | undefined
    try {
      drawn = draw(value)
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
