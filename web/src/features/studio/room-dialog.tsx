import type { ReactElement } from 'react'
import { useState } from 'react'
import type { Mode, Room } from '@/features/rooms/api'
import { isActive } from '@/features/rooms/api'
import { MODE_LABELS } from '@/features/rooms/room-table'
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

const MODES: { value: Mode; label: string }[] = [
  { value: 'standard', label: MODE_LABELS.standard },
  { value: 'cohost', label: MODE_LABELS.cohost },
]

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

  function changeOpen(open: boolean) {
    setIsOpen(open)
    if (open) setMode(room?.mode ?? 'standard')
  }

  async function save(data: FormData) {
    // A failure is reported by the query client; the form stays open
    await onSubmit({ name: String(data.get('name')).trim(), mode }).then(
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
            <DialogTitle>{room ? '编辑房间' : '新建房间'}</DialogTitle>
          </DialogHeader>
          <div className="space-y-2">
            <Label htmlFor="room-name">房间名称</Label>
            <Input
              id="room-name"
              name="name"
              defaultValue={room?.name}
              maxLength={100}
              pattern=".*\S.*"
              title="请输入房间名称"
              required
            />
          </div>
          <div className="space-y-2">
            <Label htmlFor="room-mode">直播模式</Label>
            <Select
              id="room-mode"
              items={MODES}
              value={mode}
              onValueChange={(value) => value && setMode(value)}
              disabled={isLocked}
            >
              <SelectTrigger className="w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {MODES.map((mode) => (
                  <SelectItem key={mode.value} value={mode.value}>
                    {mode.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            {isLocked && (
              <p className="text-sm text-muted-foreground">
                直播期间不能切换模式
              </p>
            )}
          </div>
          <DialogFooter>
            <Button type="submit">{room ? '保存' : '创建'}</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
