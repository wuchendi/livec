import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import { http } from '@/shared/lib/http'
import type { EventName } from './events'

export type ChannelKind = 'webhook' | 'telegram' | 'browser'

export const KIND_LABELS: Record<ChannelKind, string> = {
  webhook: 'Webhook',
  telegram: 'Telegram',
  browser: '浏览器',
}

export interface Channel {
  id: string
  kind: ChannelKind
  /** Address of a webhook, or id of a Telegram chat. Empty for browsers. */
  target: string
  /** The service never tells the secret itself. */
  has_secret: boolean
  events: EventName[]
  is_active: boolean
}

/** Values that stay the same are missing; an empty secret deletes it. */
export interface ChannelChange {
  target?: string
  secret?: string
  events?: EventName[]
  is_active?: boolean
}

/** The result of sending an event to a receiver. */
export interface Delivery {
  kind: ChannelKind
  target: string
  event: EventName | 'test'
  text: string
  at_ms: number
  duration_ms: number
  /** Missing without an answer, and for browsers. */
  status_code: number | null
  /** Code of the reason when it failed. */
  error: string | null
}

interface DeliveryPage {
  items: (Delivery & { id: number })[]
  /** Number of all deliveries. */
  total: number
  page_size: number
}

/** Names the receiver of a channel or a delivery. */
export const targetText = ({
  kind,
  target,
}: Pick<Channel, 'kind' | 'target'>) =>
  kind === 'browser' ? '管理员的浏览器' : target

const DELIVERY_ERRORS: Record<string, string> = {
  blocked: '这个地址不允许使用',
  no_browser: '没有在线的浏览器',
  refused: '对方没有接受',
  telegram_chat: '机器人发不了消息到这个 Chat ID',
  telegram_token: 'Telegram 不认识这个 Bot Token',
  timeout: '对方没有及时响应',
  unreachable: '连接不上',
}

/** Tells how a delivery went. */
export function deliveryText({ error, status_code }: Delivery) {
  if (!error) return '已送达'
  const text = DELIVERY_ERRORS[error] ?? error
  return error === 'refused' ? `${text}（${status_code}）` : text
}

const KEY = ['notifications']
const PATH = '/notifications/channels'

export const useChannelsQuery = () =>
  useQuery({
    queryKey: [...KEY, 'channels'],
    queryFn: () => http<Channel[]>('GET', PATH),
  })

export const useDeliveriesQuery = (page: number) =>
  useQuery({
    queryKey: [...KEY, 'deliveries', page],
    queryFn: () =>
      http<DeliveryPage>('GET', `/notifications/deliveries?page=${page}`),
    placeholderData: keepPreviousData,
    refetchInterval: 10_000,
  })

function useChannelMutation<Input, Result>(
  mutationFn: (input: Input) => Promise<Result>,
) {
  const client = useQueryClient()
  return useMutation({
    mutationFn,
    onSettled: () => client.invalidateQueries({ queryKey: KEY }),
  })
}

export const useSaveChannelMutation = () =>
  useChannelMutation(
    ({ id, ...values }: ChannelChange & { id?: string; kind?: ChannelKind }) =>
      id ? http('PATCH', `${PATH}/${id}`, values) : http('POST', PATH, values),
  )
export const useDeleteChannelMutation = () =>
  useChannelMutation((id: string) => http('DELETE', `${PATH}/${id}`))
export const useTestChannelMutation = () =>
  useChannelMutation((id: string) =>
    http<Delivery>('POST', `${PATH}/${id}/test`),
  )
