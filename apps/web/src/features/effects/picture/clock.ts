/** Answers after the given ms. Browsers slow down the timers of a page in the background, but not those of workers. */
self.onmessage = ({ data }: MessageEvent<number>) =>
  setTimeout(() => self.postMessage(null), data)
