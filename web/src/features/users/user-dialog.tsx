import type { ReactElement } from 'react'
import { useState } from 'react'
import type { Role } from '@/features/auth/me'
import { ROLE_LABELS, useMe } from '@/features/auth/me'
import { Button } from '@/shared/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/shared/components/ui/dialog'
import { Input } from '@/shared/components/ui/input'
import { Label } from '@/shared/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/shared/components/ui/select'
import type { User } from './api'

const ROLES: { value: Role; label: string }[] = [
  { value: 'viewer', label: ROLE_LABELS.viewer },
  { value: 'streamer', label: ROLE_LABELS.streamer },
  { value: 'admin', label: ROLE_LABELS.admin },
]

const ROLE_HINTS: Record<Role, string> = {
  viewer: '可以看直播和回放，申请上台',
  streamer: '还可以新建房间，管理自己的房间',
  admin: '可以管理所有房间和用户，查看操作记录',
}

interface Props {
  trigger: ReactElement
  /** The user to edit; a new one when missing. */
  user?: User
  /** Gets an empty password when it stays the same. */
  onSubmit: (values: {
    username: string
    password: string
    role: Role
  }) => Promise<unknown>
}

export function UserDialog({ trigger, user, onSubmit }: Props) {
  const me = useMe()
  const [isOpen, setIsOpen] = useState(false)
  const [role, setRole] = useState<Role>('viewer')

  function changeOpen(open: boolean) {
    setIsOpen(open)
    if (open) setRole(user?.role ?? 'viewer')
  }

  async function save(data: FormData) {
    // A failure is reported by the query client; the form stays open
    await onSubmit({
      username: user?.username ?? String(data.get('username')).trim(),
      password: String(data.get('password')),
      role,
    }).then(
      () => setIsOpen(false),
      () => {},
    )
  }

  return (
    <Dialog open={isOpen} onOpenChange={changeOpen}>
      <DialogTrigger render={trigger} />
      <DialogContent>
        <form
          className="contents"
          onSubmit={(event) => {
            event.preventDefault()
            void save(new FormData(event.currentTarget))
          }}
        >
          <DialogHeader>
            <DialogTitle>
              {user ? `编辑 ${user.username}` : '新建用户'}
            </DialogTitle>
          </DialogHeader>
          {!user && (
            <div className="space-y-2">
              <Label htmlFor="user-name">用户名</Label>
              <Input
                id="user-name"
                name="username"
                autoComplete="off"
                maxLength={32}
                required
              />
            </div>
          )}
          <div className="space-y-2">
            <Label htmlFor="user-password">{user ? '新密码' : '密码'}</Label>
            <Input
              id="user-password"
              name="password"
              type="password"
              autoComplete="new-password"
              placeholder={user ? '不修改请留空' : '至少 8 个字符'}
              minLength={8}
              maxLength={100}
              required={!user}
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor="user-role">身份</Label>
            <Select
              id="user-role"
              items={ROLES}
              value={role}
              onValueChange={(value) => value && setRole(value)}
              disabled={user?.id === me.id}
            >
              <SelectTrigger className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {ROLES.map(({ value, label }) => (
                  <SelectItem key={value} value={value}>
                    {label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <p className="text-sm text-muted-foreground">{ROLE_HINTS[role]}</p>
          </div>
          <DialogFooter>
            <Button type="submit">{user ? '保存' : '创建'}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
