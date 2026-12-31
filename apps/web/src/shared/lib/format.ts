export const formatDate = (ms: number) =>
  new Date(ms).toLocaleString('zh-CN', { hour12: false })

/** Such as `12/30周三 20:15`, for times within a year. */
export const formatTime = (ms: number) =>
  new Date(ms).toLocaleString('zh-CN', {
    month: 'numeric',
    day: 'numeric',
    weekday: 'short',
    hour: '2-digit',
    minute: '2-digit',
    hourCycle: 'h23',
  })

/** Gives `hh:mm`. */
export const formatClock = (ms: number) =>
  new Date(ms).toLocaleTimeString('zh-CN', {
    hour: '2-digit',
    minute: '2-digit',
    hourCycle: 'h23',
  })

/** Local time as inputs of the type `datetime-local` have it. */
export const toLocalInput = (ms: number) =>
  // Swedish dates begin with the year
  new Date(ms).toLocaleString('sv-SE').slice(0, 16).replace(' ', 'T')

/** Such as `3 小时 20 分`. */
export function formatSpan(ms: number): string {
  const minutes = Math.floor(ms / 60_000)
  if (minutes === 0) return ms > 0 ? '不到 1 分钟' : '0 分钟'
  return minutes < 60
    ? `${minutes} 分钟`
    : `${Math.floor(minutes / 60)} 小时 ${minutes % 60} 分`
}

/** Such as `2 天 03:04:05`. A second that has begun counts. */
export function formatCountdown(ms: number): string {
  const total = Math.ceil(ms / 1000)
  const days = Math.floor(total / 86_400)
  const time = [total / 3600, total / 60, total]
    .map((value, i) => Math.floor(value) % (i === 0 ? 24 : 60))
    .map((value) => String(value).padStart(2, '0'))
    .join(':')
  return days > 0 ? `${days} 天 ${time}` : time
}

/** Gives `m:ss`, or `h:mm:ss` from one hour. */
export function formatDuration(ms: number): string {
  const total = Math.round(ms / 1000)
  const hours = Math.floor(total / 3600)
  const minutes = Math.floor((total % 3600) / 60)
  const seconds = String(total % 60).padStart(2, '0')
  return hours > 0
    ? `${hours}:${String(minutes).padStart(2, '0')}:${seconds}`
    : `${minutes}:${seconds}`
}

/** Reads what `formatDuration` gives, also with the colons of Chinese keyboards. */
export const parseDuration = (text: string) =>
  text.split(/[:：]/).reduce((total, part) => total * 60 + Number(part), 0) *
  1000

/** Names a download, such as `Evening show 2026-12-30 20-15.mp4`, without what file systems refuse. */
export function fileName(name: string, ms: number): string {
  // Swedish dates begin with the year
  const date = new Date(ms).toLocaleString('sv-SE').slice(0, 16)
  return `${name.replace(/[\\/:*?"<>|]/g, '_')} ${date.replace(':', '-')}.mp4`
}
