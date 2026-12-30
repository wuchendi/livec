export const formatDate = (ms: number) =>
  new Date(ms).toLocaleString('zh-CN', { hour12: false })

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
