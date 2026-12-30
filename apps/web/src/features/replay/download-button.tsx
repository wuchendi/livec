import { DownloadIcon, LoaderCircleIcon } from 'lucide-react'
import { useEffect, useRef } from 'react'
import { toast } from 'sonner'
import { IconButton } from '@/shared/components/shell/layout/icon-button'
import { Button } from '@/shared/components/ui/button'
import { explainCode } from '@/shared/lib/explain'
import { fileName } from '@/shared/lib/format'
import type { Media } from './api'
import { useFileQuery, useRequestFileMutation } from './api'

/** Lets the browser load the file by itself. */
function save(url: string, name: string) {
  const link = document.createElement('a')
  link.href = url
  link.download = name
  link.click()
}

interface Props {
  roomId: string
  media: Media
  /** Name of the room or clip. */
  name: string
  startedMs: number
  /** Shows only an icon. */
  isSmall?: boolean
}

/** Asks for the MP4 file and downloads it once it is there. The state fills a line of its own in a wrapping row. */
export function DownloadButton({
  roomId,
  media,
  name,
  startedMs,
  isSmall = false,
}: Props) {
  const { data: file } = useFileQuery(roomId, media)
  const request = useRequestFileMutation(roomId, media)
  const target = fileName(name, startedMs)
  const wasPreparing = useRef(false)

  useEffect(() => {
    if (!file) return
    if (wasPreparing.current) {
      if (file.state === 'ready') save(file.url, target)
      if (file.state === 'none') toast.error('文件准备被中断了，请重新下载')
    }
    wasPreparing.current = file.state === 'preparing'
  }, [file, target])

  const isPreparing = file?.state === 'preparing'
  const Icon = isPreparing ? LoaderCircleIcon : DownloadIcon
  const button = {
    disabled: isPreparing || request.isPending,
    focusableWhenDisabled: true,
    onClick: () =>
      request.mutate(undefined, {
        onSuccess: (file) => file.state === 'ready' && save(file.url, target),
      }),
  }
  return (
    <>
      {isSmall ? (
        <IconButton
          label={`下载 ${name}`}
          icon={Icon}
          className={isPreparing ? '[&_svg]:animate-spin' : undefined}
          {...button}
        />
      ) : (
        <Button variant="outline" size="sm" {...button}>
          <Icon className={isPreparing ? 'animate-spin' : undefined} />
          下载 MP4
        </Button>
      )}
      {isPreparing && (
        <p
          role="status"
          className="order-last basis-full text-sm text-muted-foreground"
        >
          正在准备 MP4
          文件，完成后自动下载。时间长的回放需要几分钟，可以先离开，稍后回来下载。
        </p>
      )}
      {file?.state === 'failed' && (
        <p
          role="status"
          className="order-last basis-full text-sm text-destructive"
        >
          MP4 文件准备失败：{explainCode(file.code)}
        </p>
      )}
    </>
  )
}
