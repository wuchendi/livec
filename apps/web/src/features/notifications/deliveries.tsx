import { useState } from 'react'
import { LoadError } from '@/shared/components/load-error'
import { Notice } from '@/shared/components/notice'
import { CollectionPager } from '@/shared/components/shell/collection/collection-pager'
import { CollectionTable } from '@/shared/components/shell/collection/collection-table'
import type { ShellColumn } from '@/shared/components/shell/collection/columns'
import {
  Sheet,
  SheetContent,
  SheetHeader,
  SheetTitle,
} from '@/shared/components/ui/sheet'
import { formatDate } from '@/shared/lib/format'
import type { Delivery } from './api'
import {
  deliveryText,
  KIND_LABELS,
  targetText,
  useDeliveriesQuery,
} from './api'
import { EVENT_LABELS } from './events'

const eventText = ({ event }: Delivery) =>
  event === 'test' ? '测试' : EVENT_LABELS[event]

const Result = ({ delivery }: { delivery: Delivery }) => (
  <span
    className={
      delivery.error ? 'block truncate text-destructive' : 'block truncate'
    }
  >
    {deliveryText(delivery)}
  </span>
)

const COLUMNS: ShellColumn<Delivery & { id: number }>[] = [
  {
    key: 'time',
    header: '时间',
    width: '11rem',
    cell: (delivery) => formatDate(delivery.at_ms),
  },
  {
    key: 'event',
    header: '事件',
    width: '7rem',
    core: true,
    cell: eventText,
  },
  {
    key: 'text',
    header: '内容',
    width: 'minmax(10rem,2fr)',
    cell: (delivery) => delivery.text,
  },
  {
    key: 'target',
    header: '接收方',
    width: 'minmax(8rem,1fr)',
    cell: targetText,
  },
  {
    key: 'result',
    header: '结果',
    width: 'minmax(8rem,1fr)',
    cell: (delivery) => <Result delivery={delivery} />,
  },
]

/** Every message that was sent, or failed to. */
export function Deliveries() {
  const [page, setPage] = useState(1)
  const [opened, setOpened] = useState<Delivery>()
  const [isOpen, setIsOpen] = useState(false)
  const { data, error, refetch } = useDeliveriesQuery(page)
  return (
    <section className="pt-8">
      <h2 className="px-2 pb-2 text-sm font-semibold">消息记录</h2>
      {!data && error ? (
        <LoadError title="消息记录加载失败" error={error} onRetry={refetch} />
      ) : (
        <CollectionTable
          label="消息记录"
          columns={COLUMNS}
          rows={data?.items ?? []}
          loading={!data}
          getRowId={(delivery) => String(delivery.id)}
          onOpen={(delivery) => {
            setOpened(delivery)
            setIsOpen(true)
          }}
          empty={
            <Notice
              title="还没有消息"
              description="发出的通知会显示在这里，保留 30 天。"
            />
          }
        />
      )}
      {data && data.total > 0 && (
        <CollectionPager
          page={page}
          pageSize={data.page_size}
          total={data.total}
          onPageChange={setPage}
        />
      )}
      {opened && (
        <DeliverySheet
          delivery={opened}
          isOpen={isOpen}
          onClose={() => setIsOpen(false)}
        />
      )}
    </section>
  )
}

interface DeliverySheetProps {
  delivery: Delivery
  isOpen: boolean
  onClose: () => void
}

/** Every field of a delivery. */
function DeliverySheet({ delivery, isOpen, onClose }: DeliverySheetProps) {
  const fields = [
    ['时间', formatDate(delivery.at_ms)],
    ['内容', delivery.text],
    ['类型', KIND_LABELS[delivery.kind]],
    ['接收方', targetText(delivery)],
    ['结果', deliveryText(delivery)],
    ['状态码', delivery.status_code],
    ['耗时', `${delivery.duration_ms} 毫秒`],
  ]
  return (
    <Sheet open={isOpen} onOpenChange={(open) => !open && onClose()}>
      <SheetContent className="overflow-y-auto">
        <SheetHeader>
          <SheetTitle>{eventText(delivery)}</SheetTitle>
        </SheetHeader>
        <dl className="space-y-4 px-4 pb-6">
          {fields.map(
            ([label, value]) =>
              value !== null && (
                <div key={label}>
                  <dt className="text-muted-foreground">{label}</dt>
                  <dd className="break-words whitespace-pre-line">{value}</dd>
                </div>
              ),
          )}
        </dl>
      </SheetContent>
    </Sheet>
  )
}
