import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import { http } from '@/shared/lib/http'

export const REPORT_KINDS = {
  room: '房间',
  meeting: '会议',
  message: '消息',
  user: '用户',
}
export type ReportKind = keyof typeof REPORT_KINDS

export const OUTCOME_LABELS = { acted: '已处理', dismissed: '已驳回' }
export type Outcome = keyof typeof OUTCOME_LABELS

/** Names and texts are copies from the time of the report. */
export interface Report {
  id: number
  at_ms: number
  kind: ReportKind
  /** Null for a meeting. The room may be deleted. */
  room_id: string | null
  /** Null for a room. */
  meeting_id: string | null
  /** Name of the room or meeting. */
  room: string
  /** The reported person or the author of the message; the id is missing once the user is deleted. */
  user_id: string | null
  username: string | null
  message_id: number | null
  message: string | null
  reporter_id: string | null
  reporter: string
  reason: string
  settled_ms: number | null
  settled_by: string | null
  outcome: Outcome | null
}

interface Page {
  items: Report[]
  /** Number of all matching reports. */
  total: number
  page_size: number
}

export const useReportsQuery = (page: number, isSettled: boolean) =>
  useQuery({
    queryKey: ['reports', isSettled, page],
    queryFn: () =>
      http<Page>('GET', `/reports?page=${page}&is_settled=${isSettled}`),
    placeholderData: keepPreviousData,
    refetchInterval: 10_000,
  })

export function useSettleMutation() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: ({ id, outcome }: { id: number; outcome: Outcome }) =>
      http('POST', `/reports/${id}/settle`, { outcome }),
    onSettled: () => client.invalidateQueries({ queryKey: ['reports'] }),
  })
}

/** A message or a person in a room or meeting, or without both the place itself. */
export type Target = { message?: number; user?: string }

export const useReportMutation = (path: string) =>
  useMutation({
    mutationFn: (report: Target & { reason: string }) =>
      http('POST', `${path}/reports`, report),
  })

const WORDS_KEY = ['blocked-words']

export const useWordsQuery = () =>
  useQuery({
    queryKey: WORDS_KEY,
    queryFn: () => http<{ words: string[] }>('GET', '/blocked-words'),
  })

export function useSaveWordsMutation() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (words: string[]) => http('PUT', '/blocked-words', { words }),
    onSuccess: (_, words) => {
      client.setQueryData(WORDS_KEY, { words })
      void client.invalidateQueries({ queryKey: WORDS_KEY })
    },
  })
}
