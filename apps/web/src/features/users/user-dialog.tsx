import type { ReactElement } from 'react'
import { useState } from 'react'
import type { AccountRole } from '@/features/auth/me'
import { ACCOUNT_ROLE_LABELS, useMe } from '@/features/auth/me'
import { NewPasswordField } from '@/features/auth/password-field'
import { Field, SelectField } from '@/shared/components/field'
import { FormDialog } from '@/shared/components/form-dialog'
import type { User } from './api'

const ROLE_HINTS: Record<AccountRole, string> = {
  viewer: '可以看直播和回放，申请上台',
  streamer: '还可以新建房间，管理自己的房间',
  admin: '可以管理所有房间和用户，查看操作记录，设置通知',
}

interface Props {
  trigger: ReactElement
  /** The user to edit; a new one when missing. */
  user?: User
  /** Gets an empty password when it stays the same. */
  onSubmit: (values: {
    username: string
    password: string
    role: AccountRole
  }) => Promise<unknown>
}

export function UserDialog({ trigger, user, onSubmit }: Props) {
  const me = useMe()
  const [isOpen, setIsOpen] = useState(false)
  const [role, setRole] = useState<AccountRole>('viewer')
  return (
    <FormDialog
      trigger={trigger}
      isOpen={isOpen}
      onOpenChange={(open) => {
        setIsOpen(open)
        if (open) setRole(user?.role ?? 'viewer')
      }}
      title={user ? `编辑 ${user.username}` : '新建用户'}
      action={user ? '保存' : '创建'}
      onSubmit={(data) =>
        onSubmit({
          username: user?.username ?? String(data.get('username')).trim(),
          password: String(data.get('password')),
          role,
        })
      }
    >
      {!user && (
        <Field
          id="user-name"
          label="用户名"
          name="username"
          autoComplete="off"
          maxLength={32}
          required
        />
      )}
      <NewPasswordField
        id="user-password"
        label={user ? '新密码' : '密码'}
        name="password"
        placeholder={user && '不修改请留空'}
        required={!user}
      />
      <SelectField
        id="user-role"
        label="身份"
        options={ACCOUNT_ROLE_LABELS}
        value={role}
        onChange={setRole}
        isDisabled={user?.id === me.id}
        hint={ROLE_HINTS[role]}
      />
    </FormDialog>
  )
}
