import { useState } from 'react'
import { PermissionRequest } from '@/features/notifications/permission-request'
import type { Room } from '@/features/rooms/api'
import {
  useAnnounceMutation,
  useUnannounceMutation,
} from '@/features/rooms/api'
import { Field } from '@/shared/components/field'
import { FormDialog } from '@/shared/components/form-dialog'
import { Button } from '@/shared/components/ui/button'
import { formatTime, toLocalInput } from '@/shared/lib/format'

/** Announces the next broadcast of a room, and tells what happens then. */
export function AnnouncementEditor({ room }: { room: Room }) {
  const { announcement } = room
  const announce = useAnnounceMutation(room.id)
  const unannounce = useUnannounceMutation(room.id)
  const [isOpen, setIsOpen] = useState(false)
  return (
    <>
      {announcement && (
        <div className="text-sm">
          <p className="font-medium">{formatTime(announcement.at_ms)}</p>
          <p className="wrap-anywhere">{announcement.text}</p>
        </div>
      )}
      <div className="flex gap-2">
        <FormDialog
          trigger={
            <Button variant="outline">
              {announcement ? '修改预告' : '预告直播'}
            </Button>
          }
          isOpen={isOpen}
          onOpenChange={setIsOpen}
          title={announcement ? '修改预告' : '预告直播'}
          action="保存"
          onSubmit={(data) =>
            announce.mutateAsync({
              at_ms: new Date(String(data.get('at'))).getTime(),
              text: String(data.get('text')).trim(),
            })
          }
        >
          <Field
            id="announcement-at"
            label="开播时间"
            name="at"
            type="datetime-local"
            defaultValue={announcement ? toLocalInput(announcement.at_ms) : ''}
            hint="按这台设备的时区，一年之内"
            required
          />
          <Field
            id="announcement-text"
            label="内容（选填）"
            name="text"
            defaultValue={announcement?.text}
            maxLength={100}
          />
        </FormDialog>
        {announcement && (
          <Button
            variant="ghost"
            disabled={unannounce.isPending}
            onClick={() => unannounce.mutate()}
          >
            取消预告
          </Button>
        )}
      </div>
      <p className="text-sm text-muted-foreground">
        观众会看到时间和倒计时。到时间不会自动开播，仍然要由你点“开始直播”。
      </p>
      <PermissionRequest hint="开播前 10 分钟会用浏览器通知提醒你，那时要开着本站的任意一个页面。" />
    </>
  )
}
