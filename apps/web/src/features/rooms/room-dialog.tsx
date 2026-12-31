import type { ReactElement } from 'react'
import { useState } from 'react'
import { useMe } from '@/features/auth/me'
import { Field, SelectField } from '@/shared/components/field'
import { FormDialog } from '@/shared/components/form-dialog'
import { Label } from '@/shared/components/ui/label'
import { Textarea } from '@/shared/components/ui/textarea'
import type { Access, Mode, Room, RoomValues } from './api'
import { ACCESS_LABELS, isActive, MODE_LABELS } from './api'
import { CoverField } from './cover-field'

const ACCESS_HINTS: Record<Access, string> = {
  open: '有链接的人都可以进入',
  password: '输入密码后才能进入',
  private: '只有受邀的用户可以进入，保存后在房间列表里邀请',
}

interface Props {
  trigger: ReactElement
  /** The room to edit; a new one when missing. */
  room?: Room
  onSubmit: (values: RoomValues) => Promise<unknown>
}

export function RoomDialog({ trigger, room, onSubmit }: Props) {
  const [isOpen, setIsOpen] = useState(false)
  const [mode, setMode] = useState<Mode>('standard')
  const [access, setAccess] = useState<Access>('open')
  const isLocked = room !== undefined && isActive(room)
  const hasPassword = room?.access === 'password'
  const { cohost } = useMe()
  const isUnavailable = room?.mode === 'cohost' && !cohost
  return (
    <FormDialog
      trigger={trigger}
      isOpen={isOpen}
      onOpenChange={(open) => {
        setIsOpen(open)
        if (!open) return
        setMode(room?.mode ?? 'standard')
        setAccess(room?.access ?? 'open')
      }}
      title={room ? '编辑房间' : '新建房间'}
      action={room ? '保存' : '创建'}
      onSubmit={(data) => {
        const password = data.get('password')
        return onSubmit({
          name: String(data.get('name')).trim(),
          mode,
          description: String(data.get('description')).trim(),
          access,
          ...(password && { password: String(password) }),
        })
      }}
    >
      <Field
        id="room-name"
        label="房间名称"
        name="name"
        defaultValue={room?.name}
        maxLength={100}
        pattern=".*\S.*"
        title="请输入房间名称"
        required
      />
      <SelectField
        id="room-mode"
        label="直播模式"
        options={
          cohost || isUnavailable
            ? MODE_LABELS
            : { standard: MODE_LABELS.standard }
        }
        value={mode}
        onChange={setMode}
        isDisabled={isLocked}
        hint={
          isLocked
            ? '直播期间不能切换模式'
            : isUnavailable
              ? '这个网站没有启用连麦直播，改为单人直播后才能开播'
              : undefined
        }
      />
      <SelectField
        id="room-access"
        label="访问权限"
        options={ACCESS_LABELS}
        value={access}
        onChange={setAccess}
        isDisabled={false}
        hint={ACCESS_HINTS[access]}
      />
      {access === 'password' && (
        <Field
          id="room-password"
          label="房间密码"
          name="password"
          type="password"
          autoComplete="off"
          minLength={4}
          maxLength={64}
          placeholder={hasPassword ? '不修改请留空' : '4 到 64 个字符'}
          required={!hasPassword}
        />
      )}
      <div className="space-y-2">
        <Label htmlFor="room-description">简介（选填）</Label>
        <Textarea
          id="room-description"
          name="description"
          defaultValue={room?.description}
          maxLength={500}
          placeholder="直播内容、开播时间等，观众会在画面下方看到"
        />
      </div>
      {room && <CoverField room={room} />}
    </FormDialog>
  )
}
