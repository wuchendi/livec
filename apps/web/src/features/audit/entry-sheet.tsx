import { ROLE_LABELS } from '@/features/auth/me'
import {
  Sheet,
  SheetContent,
  SheetHeader,
  SheetTitle,
} from '@/shared/components/ui/sheet'
import { formatDate } from '@/shared/lib/format'
import { deviceText } from './device'
import type { Entry } from './entry'
import { actionText, actorText, detailText } from './entry'

/** Every field of an entry. */
export function EntrySheet({
  entry,
  isOpen,
  onClose,
}: {
  entry: Entry
  isOpen: boolean
  onClose: () => void
}) {
  const role = entry.actor_role && `（${ROLE_LABELS[entry.actor_role]}）`
  const [place, owner] = entry.meeting_id
    ? ['会议', '会议创建者']
    : ['房间', '房间主播']
  const fields = [
    ['时间', formatDate(entry.at_ms)],
    ['操作人', `${actorText(entry)}${role ?? ''}`],
    ['详情', detailText(entry)],
    [place, entry.room],
    [owner, entry.room_owner],
    [`${place}编号`, entry.meeting_id ?? entry.room_id],
    ['IP 地址', entry.ip],
    ['设备', entry.user_agent && deviceText(entry.user_agent)],
    ['浏览器标识', entry.user_agent],
    ['请求编号', entry.request_id],
    ['记录编号', String(entry.id)],
  ]
  return (
    <Sheet open={isOpen} onOpenChange={(open) => !open && onClose()}>
      <SheetContent className="overflow-y-auto">
        <SheetHeader>
          <SheetTitle>{actionText(entry)}</SheetTitle>
        </SheetHeader>
        <dl className="space-y-4 px-4 pb-6">
          {fields.map(
            ([label, value]) =>
              value &&
              value !== '—' && (
                <div key={label}>
                  <dt className="text-muted-foreground">{label}</dt>
                  <dd className="break-words">{value}</dd>
                </div>
              ),
          )}
        </dl>
      </SheetContent>
    </Sheet>
  )
}
