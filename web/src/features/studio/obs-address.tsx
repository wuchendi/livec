import { CopyIcon } from 'lucide-react'
import { toast } from 'sonner'
import { useResetStreamKeyMutation } from '@/features/rooms/api'
import { ConfirmDialog } from '@/shared/components/confirm-dialog'
import { Button } from '@/shared/components/ui/button'
import { Input } from '@/shared/components/ui/input'

/** Address for the WHIP service of OBS. The key has the form `<room>?key=<secret>`. */
export function obsAddress(streamKey: string): string {
  const [stream, query] = streamKey.split('?')
  return `${location.origin}/rtc/v1/whip/?app=live&stream=${stream}&${query}`
}

export function ObsAddress({ roomId }: { roomId: string }) {
  const reset = useResetStreamKeyMutation()
  const address = reset.data && obsAddress(reset.data.stream_key)
  if (address) {
    return (
      <div className="space-y-2">
        <div className="flex gap-2">
          <Input
            readOnly
            value={address}
            aria-label="OBS 推流地址"
            onFocus={(event) => event.target.select()}
          />
          <Button
            variant="outline"
            onClick={() =>
              navigator.clipboard.writeText(address).then(
                () => toast.success('已复制'),
                () => toast.error('复制失败，请手动选择地址'),
              )
            }
          >
            <CopyIcon />
            复制
          </Button>
        </div>
        <p className="text-sm text-muted-foreground">
          离开页面后不再显示，请先保存。在 OBS 的“直播”设置里选择 WHIP
          服务并填入服务器地址，关闭 B 帧。需要 OBS 30 或更高版本。
        </p>
      </div>
    )
  }
  return (
    <ConfirmDialog
      trigger={
        <Button variant="outline" disabled={reset.isPending}>
          生成 OBS 地址
        </Button>
      }
      title="生成新的 OBS 地址？"
      description="之前生成的地址会立即失效，用旧地址的 OBS 需要换成新地址。"
      action="生成"
      onConfirm={() => reset.mutate(roomId)}
    />
  )
}
