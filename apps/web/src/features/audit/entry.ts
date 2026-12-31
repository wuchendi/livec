import type { Role } from '@/features/auth/me'
import { ROLE_LABELS } from '@/features/auth/me'
import { pauseText } from '@/features/chat/pause'
import type { Outcome, ReportKind } from '@/features/moderation/api'
import { OUTCOME_LABELS, REPORT_KINDS } from '@/features/moderation/api'
import type { ChannelKind } from '@/features/notifications/api'
import { KIND_LABELS } from '@/features/notifications/api'
import type { Access, Mode } from '@/features/rooms/api'
import { ACCESS_LABELS, MODE_LABELS } from '@/features/rooms/api'
import { formatDate, formatDuration } from '@/shared/lib/format'

type Value = string | number | boolean

export interface Entry {
  id: number
  at_ms: number
  /** Missing for what the service did by itself, and for refused sign-ins. */
  actor: string | null
  actor_role: Role | null
  action: string
  room_id: string | null
  meeting_id: string | null
  /** Name of the room or meeting. */
  room: string | null
  /** Creator of the room or meeting. */
  room_owner: string | null
  ip: string | null
  user_agent: string | null
  request_id: string | null
  detail: {
    name?: string
    mode?: Mode
    access?: Access
    has_password?: boolean
    /** Old and new value by field. */
    changes?: Partial<Record<keyof typeof FIELDS, [Value, Value]>> | null
    guest?: string
    status?: string
    user?: string | null
    /** A message, or the text of an announcement. */
    text?: string
    /** Announced time. */
    at_ms?: number
    role?: Role
    is_password_reset?: boolean
    reason?: string
    duration_ms?: number | null
    /** Range of a clip in its replay. */
    start_ms?: number
    end_ms?: number
    /** Recorded files that a replay lacks. */
    missing_parts?: number
    channel?: ChannelKind
    /** Whether a channel sends something. */
    is_active?: boolean
    source?: string
    /** What a report is about. */
    kind?: ReportKind
    outcome?: Outcome
    /** Blocked words. */
    added?: string[]
    removed?: string[]
  } | null
}

/** The first part of an action. */
export const KINDS = {
  all: '全部操作',
  session: '登录',
  broadcast: '直播',
  stage: '连麦',
  room: '房间',
  meeting: '会议',
  chat: '聊天',
  replay: '回放',
  clip: '片段',
  user: '用户',
  notification: '通知',
  report: '举报',
  word: '屏蔽词',
}
export type Kind = keyof typeof KINDS

const ACTIONS: Record<string, string> = {
  'session.create': '登录',
  'session.delete': '退出登录',
  'session.refuse': '登录被拒',
  'room.create': '新建房间',
  'room.update': '修改房间',
  'room.delete': '删除房间',
  'room.reset_key': '重置推流码',
  'room.invite': '邀请用户',
  'room.uninvite': '取消邀请',
  'room.cover': '设置封面',
  'room.uncover': '移除封面',
  'room.announce': '预告直播',
  'room.unannounce': '取消预告',
  'room.refuse_password': '房间密码被拒',
  'broadcast.start': '开始直播',
  'broadcast.connect': '推流接入',
  'broadcast.live': '开播成功',
  'broadcast.interrupt': '直播中断',
  'broadcast.resume': '直播恢复',
  'broadcast.end': '结束直播',
  'stage.join': '主播上台',
  'stage.request': '申请上台',
  'stage.accept': '同意上台',
  'stage.dismiss': '请嘉宾下台',
  'stage.mute': '静音嘉宾',
  'stage.leave': '嘉宾离开',
  'meeting.create': '新建会议',
  'meeting.update': '修改会议',
  'meeting.delete': '删除会议',
  'meeting.refuse_password': '会议密码被拒',
  'meeting.join': '加入会议',
  'meeting.leave': '离开会议',
  'meeting.remove': '移出会议',
  'meeting.mute': '静音参会者',
  'meeting.lock': '锁定会议',
  'meeting.unlock': '解除锁定',
  'meeting.hand_over': '移交主持人',
  'meeting.end': '结束会议',
  'chat.delete_message': '删除消息',
  'chat.mute': '禁言',
  'chat.unmute': '解除禁言',
  'replay.ready': '回放生成',
  'replay.fail': '回放生成失败',
  'replay.delete': '回放删除',
  'clip.create': '剪辑片段',
  'clip.rename': '重命名片段',
  'clip.delete': '删除片段',
  'user.create': '新建用户',
  'user.update': '修改用户',
  'user.ban': '封禁用户',
  'user.unban': '解封用户',
  'user.delete': '删除用户',
  'user.change_password': '修改自己的密码',
  'user.refuse_password': '修改密码被拒',
  'notification.create': '新建通知',
  'notification.update': '修改通知',
  'notification.delete': '删除通知',
  'report.create': '提交举报',
  'report.settle': '处理举报',
  'word.update': '修改屏蔽词',
}

const REASONS: Record<string, string> = {
  wrong_password: '密码错误',
  unknown_user: '用户名不存在',
  banned: '账号已被封禁',
  too_many_passwords: '错误次数太多，这个 IP 暂停 5 分钟',
  stopped: '主播结束',
  forced: '管理员停止',
  publisher_lost: '中断后没有恢复',
  never_started: '一直没有画面',
  room_deleted: '房间已删除',
  expired: '超过保留时间',
}

const FIELDS = {
  name: '名称',
  mode: '模式',
  access: '访问权限',
  role: '身份',
  description: '简介',
  chat_pause_seconds: '慢速模式',
  has_password: '密码',
}
const SOURCES: Record<string, string> = {
  browser: '浏览器',
  software: '推流软件',
}
const VALUES: Record<string, string> = {
  ...MODE_LABELS,
  ...ACCESS_LABELS,
  ...ROLE_LABELS,
}

export const actionText = ({ action, detail }: Entry) =>
  detail?.status === 'rejected' ? '拒绝上台' : (ACTIONS[action] ?? action)

export const actorText = ({ actor, action }: Entry) =>
  actor ??
  (action === 'session.refuse' || action === 'room.refuse_password'
    ? '未登录'
    : '系统')

export function detailText({ action, detail }: Entry): string {
  if (!detail) return '—'
  const changes = Object.entries(detail.changes ?? {}).map(
    ([field, [old, now]]) => {
      const text = (value: Value) => {
        if (typeof value === 'boolean') return value ? '有' : '无'
        if (typeof value === 'number') return pauseText(value)
        // Other texts may look like one of these
        const isKnown = ['mode', 'access', 'role'].includes(field)
        return (isKnown && VALUES[value]) || value || '（空）'
      }
      return `${FIELDS[field as keyof typeof FIELDS]}：${text(old)} → ${text(now)}`
    },
  )
  const parts = [
    detail.reason && `原因：${REASONS[detail.reason] ?? detail.reason}`,
    detail.user && `用户：${detail.user}`,
    detail.at_ms && `开播时间：${formatDate(detail.at_ms)}`,
    detail.text &&
      `${action === 'room.announce' ? '内容' : '消息'}：${detail.text}`,
    detail.role && `身份：${ROLE_LABELS[detail.role]}`,
    detail.is_password_reset && '重置了密码',
    detail.guest && `嘉宾：${detail.guest}`,
    detail.name && `名称：${detail.name}`,
    detail.mode && `模式：${MODE_LABELS[detail.mode]}`,
    detail.access && `访问权限：${ACCESS_LABELS[detail.access]}`,
    detail.has_password && '需要密码',
    detail.source && `来源：${SOURCES[detail.source] ?? detail.source}`,
    detail.duration_ms && `时长：${formatDuration(detail.duration_ms)}`,
    detail.end_ms !== undefined &&
      `范围：${formatDuration(detail.start_ms ?? 0)} 到 ${formatDuration(detail.end_ms)}`,
    detail.missing_parts && `缺少片段：${detail.missing_parts} 个`,
    detail.channel && `通道：${KIND_LABELS[detail.channel]}`,
    detail.kind && `对象：${REPORT_KINDS[detail.kind]}`,
    detail.outcome && `结果：${OUTCOME_LABELS[detail.outcome]}`,
    detail.added?.length && `新增：${detail.added.join('、')}`,
    detail.removed?.length && `删除：${detail.removed.join('、')}`,
    detail.is_active === false && '已停用',
    ...changes,
  ]
  return parts.filter(Boolean).join('，') || '—'
}
