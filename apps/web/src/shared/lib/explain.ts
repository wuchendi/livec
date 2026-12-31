import { HttpError } from './http'

/** Texts for the error codes of the service. */
const MESSAGES: Record<string, string> = {
  signed_out: '登录已过期，请重新登录',
  wrong_login: '用户名或密码不正确',
  too_many_passwords: '密码错误次数太多，请 5 分钟后再试',
  banned: '这个账号已被封禁，请联系管理员',
  forbidden: '没有权限',
  room_not_found: '房间不存在或已删除',
  room_password: '这个房间需要密码',
  room_private: '这是私密房间，只有受邀的用户可以进入',
  no_room_password: '这个房间已经不需要密码了',
  wrong_room_password: '房间密码不正确',
  invalid_room_password: '房间密码需要 4 到 64 个字符',
  user_not_found: '用户不存在或已删除',
  no_broadcast: '直播已经结束',
  quality_busy: '看其他清晰度的直播间太多了，现在只能看原画',
  quality_unavailable: '这个清晰度现在看不了，继续播放原画',
  broadcast_active: '房间正在直播，请先结束直播',
  mode_unavailable: '这个网站没有启用连麦直播，请改用单人直播',
  other_broadcast_active: '主播的另一个房间还在直播，请先结束那一场',
  invalid_description: '简介最多 500 个字',
  invalid_time: '开播时间要在现在之后、一年之内',
  invalid_announcement: '预告的内容最多 100 个字',
  invalid_picture: '这个文件不能用作封面，请换一张图片',
  cover_not_found: '这个房间没有封面',
  broadcast_not_found: '这场直播的数据不存在或已删除',
  invalid_name: '名称需要 1 到 100 个字',
  stage_full: '台上最多 4 人，请先让一位嘉宾下台',
  request_gone: '对方已经取消申请或下台',
  no_microphone: '对方没有打开麦克风',
  too_many_requests: '请求太多了，请稍后再试',
  stage_unavailable: '连麦服务暂时不可用，请稍后再试',
  meetings_unavailable: '这个网站没有启用会议',
  meeting_not_found: '会议不存在或已删除',
  meeting_password: '这个会议需要密码',
  no_meeting_password: '这个会议已经不需要密码了',
  wrong_meeting_password: '会议密码不正确',
  invalid_meeting_password: '会议密码需要 4 到 64 个字符',
  invalid_guest_name: '姓名需要 1 到 20 个字',
  meeting_locked: '主持人锁定了会议，现在不能加入',
  meeting_full: '会议最多 10 人，现在已经满了',
  meeting_removed: '主持人把你移出了这次会议，它结束前你不能再加入',
  meeting_ended: '这次会议已经结束',
  not_in_meeting: '你或对方已经不在会议中',
  cannot_remove: '不能移出会议的创建者、管理员和主持人',
  screen_taken: '有人正在共享屏幕，对方停止后你才能共享',
  invalid_message: '消息需要 1 到 200 个字',
  too_many_messages: '发得太快了，请稍等几秒',
  chat_pause: '房间开了慢速模式，请过一会儿再发',
  muted: '你在这个房间被禁言了',
  message_gone: '这条消息已经删除了',
  blocked_word: '内容包含屏蔽词，请修改后再试',
  invalid_words: '屏蔽词不能重复，每个最多 50 个字，总共最多 1000 个',
  invalid_report: '一次只能举报一条消息或一个用户',
  invalid_reason: '举报原因需要 1 到 200 个字',
  too_many_reports: '举报太频繁了，请稍后再试',
  report_settled: '这条举报已经有人处理了',
  report_not_found: '这条举报不存在或已删除',
  own_account: '不能封禁、删除自己，也不能修改自己的身份',
  username_taken: '这个用户名已经有人用了',
  invalid_username: '用户名需要 1 到 32 个字，只能用文字、数字和 . _ -',
  password_length: '密码需要 10 到 100 个字符',
  password_common: '这个密码太常见，容易被猜到，请换一个',
  wrong_password: '当前密码不正确',
  no_events: '请至少选择一个事件',
  invalid_url: 'URL 不对，或指向不允许的地址',
  key_required: '改了 URL，需要重新填写 API Key',
  invalid_key: 'API Key 只能包含英文字母、数字和符号，不能有空格',
  invalid_token: 'Bot Token 的格式不对，请从 @BotFather 完整复制',
  invalid_chat: 'Chat ID 不对，它是一个数字，群组的 ID 以负号开头',
  too_many_channels: '最多添加 20 个通知通道',
  channel_not_found: '这个通知通道已经删除了',
  recording_not_found: '回放不存在或已过期',
  clip_not_found: '片段不存在或已删除',
  invalid_range: '开始和结束要在回放的时间之内，结束要在开始之后',
  clip_too_short: '片段至少要有 2 秒',
  too_many_clips: '一段回放最多 50 个片段，请先删除一些',
  clips_waiting: '这个房间已经有 5 个片段正在生成，请稍后再试',
  files_waiting: '正在准备的文件太多了，请稍后再试',
  disk_full: '服务器的磁盘空间不够，请联系管理员',
  mixed_sound:
    '直播中途声音格式变了，无法合成一个文件。可以剪一个只包含其中一段的片段，再下载',
  conversion_failed: '生成文件时出错，请再试一次',
}

const DEVICE_ERRORS: Record<string, string> = {
  NotAllowedError: '没有获得摄像头、麦克风或屏幕的使用权限',
  NotFoundError: '没有找到摄像头或麦克风',
  NotReadableError: '摄像头或麦克风正被其他程序占用',
}

export const explainCode = (code: string) =>
  MESSAGES[code] ?? '服务暂时不可用，请稍后再试'

/** Turns any failure into a text for the user. */
export function explain(error: unknown): string {
  if (error instanceof HttpError && error.status === 413)
    return '文件太大了，请换一个小一点的'
  if (error instanceof HttpError) return explainCode(error.code)
  if (error instanceof DOMException && DEVICE_ERRORS[error.name])
    return DEVICE_ERRORS[error.name]!
  return '连接失败，请检查网络后再试'
}
