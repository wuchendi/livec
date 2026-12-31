import { useState } from 'react'
import { LoadError } from '@/shared/components/load-error'
import { Notice } from '@/shared/components/notice'
import { CollectionPager } from '@/shared/components/shell/collection/collection-pager'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/shared/components/ui/select'
import { useReportsQuery } from './api'
import { BlockedWords } from './blocked-words'
import { ReportCard } from './report-card'

const STATES = [
  { value: 'open', label: '待处理' },
  { value: 'settled', label: '处理记录' },
]

export const ModerationPage = () => (
  <>
    <PageHeader title="内容审核" />
    <div className="grid items-start gap-6 pt-4 lg:grid-cols-[minmax(0,1fr)_20rem]">
      <Reports />
      <BlockedWords />
    </div>
  </>
)

function Reports() {
  const [page, setPage] = useState(1)
  const [state, setState] = useState('open')
  const { data, error, refetch, isPlaceholderData } = useReportsQuery(
    page,
    state === 'settled',
  )
  // The last report of the page was settled
  if (data?.items.length === 0 && page > 1 && !isPlaceholderData)
    setPage(page - 1)
  return (
    <section className="space-y-3">
      <div className="flex items-center justify-between">
        <h2 className="text-sm font-medium">举报</h2>
        <Select
          items={STATES}
          value={state}
          onValueChange={(value) => {
            setState(value ?? 'open')
            setPage(1)
          }}
        >
          <SelectTrigger aria-label="举报状态" className="w-32">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {STATES.map((item) => (
              <SelectItem key={item.value} value={item.value}>
                {item.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>
      {!data && error && (
        <LoadError title="举报加载失败" error={error} onRetry={refetch} />
      )}
      {data?.total === 0 && (
        <Notice
          title={state === 'open' ? '没有待处理的举报' : '没有处理记录'}
          description="用户对房间、会议、消息和其他用户的举报会显示在这里，保留 180 天。"
        />
      )}
      {data && data.total > 0 && (
        <>
          <ul aria-label="举报" className="space-y-3">
            {data.items.map((report) => (
              <ReportCard key={report.id} report={report} />
            ))}
          </ul>
          <CollectionPager
            page={page}
            pageSize={data.page_size}
            total={data.total}
            onPageChange={setPage}
          />
        </>
      )}
    </section>
  )
}
