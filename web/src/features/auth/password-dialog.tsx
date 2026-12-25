import { useMutation } from '@tanstack/react-query'
import { toast } from 'sonner'
import { Button } from '@/shared/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/shared/components/ui/dialog'
import { Input } from '@/shared/components/ui/input'
import { Label } from '@/shared/components/ui/label'
import { http } from '@/shared/lib/http'

interface Props {
  isOpen: boolean
  onOpenChange: (isOpen: boolean) => void
}

/** Changes the own password. */
export function PasswordDialog({ isOpen, onOpenChange }: Props) {
  const change = useMutation({
    mutationFn: (passwords: { current: string; new: string }) =>
      http('PUT', '/me/password', passwords),
    onSuccess: () => {
      toast.success('密码已修改，其他设备需要重新登录')
      onOpenChange(false)
    },
  })
  return (
    <Dialog open={isOpen} onOpenChange={onOpenChange}>
      <DialogContent>
        <form
          className="contents"
          onSubmit={(event) => {
            event.preventDefault()
            const data = new FormData(event.currentTarget)
            change.mutate({
              current: String(data.get('current')),
              new: String(data.get('new')),
            })
          }}
        >
          <DialogHeader>
            <DialogTitle>修改密码</DialogTitle>
          </DialogHeader>
          <div className="space-y-2">
            <Label htmlFor="current-password">当前密码</Label>
            <Input
              id="current-password"
              name="current"
              type="password"
              autoComplete="current-password"
              required
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor="new-password">新密码</Label>
            <Input
              id="new-password"
              name="new"
              type="password"
              autoComplete="new-password"
              placeholder="至少 8 个字符"
              minLength={8}
              maxLength={100}
              required
            />
          </div>
          <DialogFooter>
            <Button type="submit" disabled={change.isPending}>
              保存
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
