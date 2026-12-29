import type { ReactElement } from 'react'
import { useState } from 'react'
import { Field, SelectField } from '@/shared/components/field'
import { FormDialog } from '@/shared/components/form-dialog'
import { Button } from '@/shared/components/ui/button'
import { Checkbox } from '@/shared/components/ui/checkbox'
import { Label } from '@/shared/components/ui/label'
import type { Channel, ChannelKind } from './api'
import { KIND_LABELS, useSaveChannelMutation } from './api'
import type { EventName } from './events'
import { EVENT_LABELS, EVENTS } from './events'
import { requestPermission, usePermission } from './permission'

interface Props {
  trigger: ReactElement
  /** The channel to edit; a new one when missing. */
  channel?: Channel
}

export function ChannelDialog({ trigger, channel }: Props) {
  const save = useSaveChannelMutation()
  const [isOpen, setIsOpen] = useState(false)
  const [kind, setKind] = useState<ChannelKind>('webhook')
  const [target, setTarget] = useState('')
  const hasSecret = !!channel?.has_secret
  // The service does not send a stored key to another address
  const isMoved =
    hasSecret && kind === 'webhook' && target.trim() !== channel.target

  function submit(data: FormData) {
    const secret = String(data.get('secret') ?? '').trim()
    const values = {
      ...(kind !== 'browser' && { target: target.trim() }),
      // An empty one deletes the key of a webhook
      ...((secret || isMoved || data.has('no_key')) && { secret }),
      events: data.getAll('events') as EventName[],
    }
    return save.mutateAsync(
      channel
        ? { id: channel.id, ...values }
        : { kind, is_active: true, ...values },
    )
  }

  return (
    <FormDialog
      trigger={trigger}
      isOpen={isOpen}
      onOpenChange={(open) => {
        setIsOpen(open)
        if (!open) return
        setKind(channel?.kind ?? 'webhook')
        setTarget(channel?.target ?? '')
      }}
      title={channel ? '编辑通知' : '新建通知'}
      action={channel ? '保存' : '创建'}
      onSubmit={submit}
    >
      {!channel && (
        <SelectField
          id="channel-kind"
          label="类型"
          options={KIND_LABELS}
          value={kind}
          onChange={(kind) => {
            setKind(kind)
            setTarget('')
          }}
          isDisabled={false}
        />
      )}
      {kind === 'webhook' && (
        <>
          <Field
            id="channel-target"
            label="URL"
            type="url"
            value={target}
            onChange={(event) => setTarget(event.target.value)}
            placeholder="https://example.com/webhook"
            hint="事件以 JSON 格式 POST 到这个地址"
            required
          />
          <Field
            key="key"
            id="channel-secret"
            label="API Key（选填）"
            name="secret"
            type="password"
            autoComplete="new-password"
            placeholder={hasSecret && !isMoved ? '不修改请留空' : undefined}
            hint={
              isMoved
                ? 'URL 改了，请重新填写，留空则不再发送'
                : '通过 Authorization: Bearer 头发送'
            }
          />
          {hasSecret && !isMoved && (
            <Label className="font-normal">
              <Checkbox name="no_key" />
              删除已保存的 API Key
            </Label>
          )}
        </>
      )}
      {kind === 'telegram' && (
        <>
          <Field
            key="token"
            id="channel-secret"
            label="Bot Token"
            name="secret"
            type="password"
            autoComplete="new-password"
            placeholder={hasSecret ? '不修改请留空' : undefined}
            hint="从 Telegram 的 @BotFather 获取"
            required={!hasSecret}
          />
          <Field
            id="channel-target"
            label="Chat ID"
            value={target}
            onChange={(event) => setTarget(event.target.value)}
            hint="用户、群组或频道的数字 ID。先给机器人发一条消息，或把它拉进群"
            required
          />
        </>
      )}
      {kind === 'browser' && <Permission />}
      <fieldset className="space-y-2">
        <legend className="text-sm leading-none font-medium">事件</legend>
        <div className="grid grid-cols-2 gap-x-4 gap-y-3 pt-1">
          {EVENTS.map((event) => (
            <Label key={event} className="font-normal">
              <Checkbox
                name="events"
                value={event}
                defaultChecked={channel?.events.includes(event) ?? true}
              />
              {EVENT_LABELS[event]}
            </Label>
          ))}
        </div>
      </fieldset>
    </FormDialog>
  )
}

const PERMISSION_LABELS = {
  default: '此浏览器还没有允许通知。',
  granted: '此浏览器已允许通知。',
  denied: '此浏览器屏蔽了通知，请在浏览器的站点设置中允许。',
  unsupported: '此浏览器不支持通知。',
}

function Permission() {
  const permission = usePermission()
  return (
    <div className="space-y-2">
      <p className="text-sm text-muted-foreground">
        {PERMISSION_LABELS[permission]}
        管理员开着页面时才会显示通知，每个浏览器都要允许一次。
      </p>
      {permission === 'default' && (
        <Button
          type="button"
          variant="outline"
          onClick={() => void requestPermission()}
        >
          允许通知
        </Button>
      )}
    </div>
  )
}
