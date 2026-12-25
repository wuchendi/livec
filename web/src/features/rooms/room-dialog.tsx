import type { ReactElement } from 'react'
import { useState } from 'react'
import { Field, SelectField } from '@/shared/components/field'
import { FormDialog } from '@/shared/components/form-dialog'
import type { Mode, Room } from './api'
import { isActive, MODE_LABELS } from './api'

interface Props {
  trigger: ReactElement
  /** The room to edit; a new one when missing. */
  room?: Room
  onSubmit: (values: { name: string; mode: Mode }) => Promise<unknown>
}

export function RoomDialog({ trigger, room, onSubmit }: Props) {
  const [isOpen, setIsOpen] = useState(false)
  const [mode, setMode] = useState<Mode>('standard')
  const isLocked = room !== undefined && isActive(room)
  return (
    <FormDialog
      trigger={trigger}
      isOpen={isOpen}
      onOpenChange={(open) => {
        setIsOpen(open)
        if (open) setMode(room?.mode ?? 'standard')
      }}
      title={room ? '编辑房间' : '新建房间'}
      action={room ? '保存' : '创建'}
      onSubmit={(data) =>
        onSubmit({ name: String(data.get('name')).trim(), mode })
      }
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
        options={MODE_LABELS}
        value={mode}
        onChange={setMode}
        isDisabled={isLocked}
        hint={isLocked ? '直播期间不能切换模式' : undefined}
      />
    </FormDialog>
  )
}
