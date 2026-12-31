import { Button } from '@/shared/components/ui/button'
import { requestPermission, usePermission } from './permission'

const LABELS = {
  default: '此浏览器还没有允许通知。',
  granted: '此浏览器已允许通知。',
  denied: '此浏览器屏蔽了通知，请在浏览器的站点设置中允许。',
  unsupported: '此浏览器不支持通知。',
}

/** Tells whether this browser may show notifications, and asks for it. */
export function PermissionRequest({ hint }: { hint: string }) {
  const permission = usePermission()
  return (
    <div className="space-y-2">
      <p className="text-sm text-muted-foreground">
        {LABELS[permission]}
        {hint}
      </p>
      {permission === 'default' && (
        <Button
          type="button"
          variant="outline"
          onClick={() => void requestPermission()}
        >
          允许通知
        </Button>
      )}
    </div>
  )
}
