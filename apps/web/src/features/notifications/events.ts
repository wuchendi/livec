export const EVENT_LABELS = {
  'broadcast.remind': '开播提醒',
  'broadcast.live': '开始直播',
  'broadcast.interrupt': '直播中断',
  'broadcast.resume': '直播恢复',
  'broadcast.end': '直播结束',
  'replay.ready': '回放已生成',
  'replay.fail': '回放生成失败',
  'alert.firing': '告警',
  'alert.resolved': '告警恢复',
  'report.create': '收到举报',
}
export type EventName = keyof typeof EVENT_LABELS

export const EVENTS = Object.keys(EVENT_LABELS) as EventName[]

/** An event with its texts, as browsers and webhooks get it. */
export interface Notice {
  event: EventName | 'test'
  at_ms: number
  title: string
  text: string
  room: { id: string; name: string } | null
}
