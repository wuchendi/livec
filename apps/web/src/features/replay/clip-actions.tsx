import { PencilIcon, Trash2Icon } from 'lucide-react'
import { useState } from 'react'
import { ConfirmDialog } from '@/shared/components/confirm-dialog'
import { Field } from '@/shared/components/field'
import { FormDialog } from '@/shared/components/form-dialog'
import { IconButton } from '@/shared/components/shell/layout/icon-button'
import type { Clip } from './api'
import { useDeleteClipMutation, useRenameClipMutation } from './api'
import { DownloadButton } from './download-button'

interface Props {
  roomId: string
  clip: Clip
  /** Start of the broadcast. */
  startedMs: number
}

/** Buttons for those who manage the room. */
export function ClipActions({ roomId, clip, startedMs }: Props) {
  const [isRenaming, setIsRenaming] = useState(false)
  const rename = useRenameClipMutation(roomId, clip.id)
  const remove = useDeleteClipMutation(roomId, clip.id)
  return (
    <>
      <FormDialog
        trigger={<IconButton label={`重命名 ${clip.name}`} icon={PencilIcon} />}
        isOpen={isRenaming}
        onOpenChange={setIsRenaming}
        title="重命名片段"
        action="保存"
        onSubmit={(data) => rename.mutateAsync(String(data.get('name')).trim())}
      >
        <ClipName id="new-clip-name" defaultValue={clip.name} />
      </FormDialog>
      <ConfirmDialog
        trigger={
          <IconButton
            label={`删除 ${clip.name}`}
            icon={Trash2Icon}
            disabled={remove.isPending}
          />
        }
        title={`删除“${clip.name}”？`}
        description="分享出去的链接会立即失效，不能恢复。回放本身不受影响。"
        action="删除"
        onConfirm={() => remove.mutate(undefined)}
      />
      {clip.state === 'ready' && (
        <DownloadButton
          roomId={roomId}
          media={{ kind: 'clips', id: clip.id }}
          name={clip.name}
          startedMs={startedMs}
          isSmall
        />
      )}
      {clip.state === 'failed' && (
        <p className="order-last basis-full text-sm text-destructive">
          这个片段没有生成，可能是服务器磁盘空间不够。请删除后重新剪辑。
        </p>
      )}
    </>
  )
}

export const ClipName = (props: { id: string; defaultValue?: string }) => (
  <Field
    label="片段名称"
    name="name"
    maxLength={100}
    pattern=".*\S.*"
    title="请输入片段名称"
    autoComplete="off"
    required
    {...props}
  />
)
