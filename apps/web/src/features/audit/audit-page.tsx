import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { LoadError } from '@/shared/components/load-error'
import { Notice } from '@/shared/components/notice'
import { CollectionPager } from '@/shared/components/shell/collection/collection-pager'
import { CollectionTable } from '@/shared/components/shell/collection/collection-table'
import type { ShellColumn } from '@/shared/components/shell/collection/columns'
import { PageBody } from '@/shared/components/shell/layout/page-body'
import { PageHeader } from '@/shared/components/shell/layout/page-header'
import { Input } from '@/shared/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/shared/components/ui/select'
import { formatDate } from '@/shared/lib/format'
import { http } from '@/shared/lib/http'
import type { Entry, Kind } from './entry'
import { actionText, actorText, detailText, KINDS } from './entry'
import { EntrySheet } from './entry-sheet'

interface Page {
  items: Entry[]
  /** Number of all matching entries. */
  total: number
  page_size: number
}

const COLUMNS: ShellColumn<Entry>[] = [
  {
    key: 'time',
    header: '时间',
    width: '11rem',
    cell: (e) => formatDate(e.at_ms),
  },
  { key: 'actor', header: '操作人', width: '6rem', cell: actorText },
  {
    key: 'action',
    header: '操作',
    width: '8rem',
    core: true,
    cell: actionText,
  },
  {
    key: 'room',
    header: '房间或会议',
    width: 'minmax(6rem,1fr)',
    cell: (e) => e.room ?? '—',
  },
  {
    key: 'detail',
    header: '详情',
    width: 'minmax(10rem,2fr)',
    cell: detailText,
  },
  { key: 'ip', header: 'IP 地址', width: '9rem', cell: (e) => e.ip ?? '—' },
]

const KIND_ITEMS = Object.entries(KINDS).map(([value, label]) => ({
  value,
  label,
}))

export function AuditPage() {
  const [page, setPage] = useState(1)
  const [kind, setKind] = useState<Kind>('all')
  const [search, setSearch] = useState('')
  const [opened, setOpened] = useState<Entry>()
  const [isOpen, setIsOpen] = useState(false)
  const query = new URLSearchParams({ page: String(page) })
  if (kind !== 'all') query.set('kind', kind)
  if (search.trim()) query.set('search', search.trim())
  const path = `/audit?${query}`
  const { data, error, refetch } = useQuery({
    queryKey: ['audit', path],
    queryFn: () => http<Page>('GET', path),
    placeholderData: keepPreviousData,
  })
  return (
    <>
      <PageHeader title="操作记录" />
      <PageBody fill>
        <div className="flex gap-2 px-2 py-2">
          <Input
            type="search"
            aria-label="搜索"
            placeholder="搜索用户、房间、会议或 IP"
            className="max-w-64"
            value={search}
            onChange={(event) => {
              setSearch(event.target.value)
              setPage(1)
            }}
          />
          <Select
            items={KIND_ITEMS}
            value={kind}
            onValueChange={(value) => {
              setKind(value as Kind)
              setPage(1)
            }}
          >
            <SelectTrigger aria-label="操作类型" className="w-32">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {KIND_ITEMS.map((item) => (
                <SelectItem key={item.value} value={item.value}>
                  {item.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        {!data && error ? (
          <LoadError title="操作记录加载失败" error={error} onRetry={refetch} />
        ) : (
          <>
            <CollectionTable
              label="操作记录"
              columns={COLUMNS}
              rows={data?.items ?? []}
              loading={!data}
              getRowId={(entry) => String(entry.id)}
              onOpen={(entry) => {
                setOpened(entry)
                setIsOpen(true)
              }}
              empty={
                <Notice
                  title="没有操作记录"
                  description="登录、管理房间、直播和开会时的操作会显示在这里，保留 180 天。"
                />
              }
            />
            {data && (
              <CollectionPager
                page={page}
                pageSize={data.page_size}
                total={data.total}
                onPageChange={setPage}
              />
            )}
          </>
        )}
      </PageBody>
      {opened && (
        <EntrySheet
          entry={opened}
          isOpen={isOpen}
          onClose={() => setIsOpen(false)}
        />
      )}
    </>
  )
}
