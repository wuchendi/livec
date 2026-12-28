/** Choices for the pause between two messages of a person, in seconds. */
export const PAUSES = [0, 5, 10, 30, 60, 300]

export function pauseText(seconds: number): string {
  if (seconds === 0) return '关闭'
  return seconds % 60 ? `${seconds} 秒` : `${seconds / 60} 分钟`
}
