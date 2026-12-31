import type { ReactElement } from 'react'
import { useState } from 'react'
import { Field } from '@/shared/components/field'
import { FormDialog } from '@/shared/components/form-dialog'
import { Checkbox } from '@/shared/components/ui/checkbox'
import { Label } from '@/shared/components/ui/label'
import type { MeetingEntry, MeetingValues } from './api'

interface Props {
  trigger: ReactElement
  /** The meeting to edit; a new one when missing. */
  meeting?: MeetingEntry
  onSubmit: (values: MeetingValues) => Promise<unknown>
}

export function MeetingDialog({ trigger, meeting, onSubmit }: Props) {
  const [isOpen, setIsOpen] = useState(false)
  const [needsPassword, setNeedsPassword] = useState(false)
  const hasPassword = meeting?.has_password ?? false
  return (
    <FormDialog
      trigger={trigger}
      isOpen={isOpen}
      onOpenChange={(open) => {
        setIsOpen(open)
        if (open) setNeedsPassword(hasPassword)
      }}
      title={meeting ? '编辑会议' : '新建会议'}
      action={meeting ? '保存' : '创建'}
      onSubmit={(data) => {
        const password = data.get('password')
        return onSubmit({
          name: String(data.get('name')).trim(),
          ...(password && { password: String(password) }),
          ...(hasPassword && !needsPassword && { password: null }),
        })
      }}
    >
      <Field
        id="meeting-name"
        label="会议名称"
        name="name"
        defaultValue={meeting?.name}
        maxLength={100}
        pattern=".*\S.*"
        title="请输入会议名称"
        required
      />
      <Label>
        <Checkbox checked={needsPassword} onCheckedChange={setNeedsPassword} />
        加入时需要密码
      </Label>
      {needsPassword && (
        <Field
          id="meeting-password"
          label="会议密码"
          name="password"
          type="password"
          autoComplete="off"
          minLength={4}
          maxLength={64}
          placeholder={hasPassword ? '不修改请留空' : '4 到 64 个字符'}
          required={!hasPassword}
        />
      )}
    </FormDialog>
  )
}
