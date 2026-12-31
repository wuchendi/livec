import { ImageIcon } from 'lucide-react'
import { useRef, useState } from 'react'
import { Button } from '@/shared/components/ui/button'
import { toJpeg } from '@/shared/lib/picture'
import type { Room } from './api'
import { useRemoveCoverMutation, useSetCoverMutation } from './api'

/** Shows, changes and removes the cover of a room, at once and apart from the form around it. */
export function CoverField({ room }: { room: Room }) {
  const set = useSetCoverMutation(room.id)
  const remove = useRemoveCoverMutation(room.id)
  const input = useRef<HTMLInputElement>(null)
  const [isShrinking, setIsShrinking] = useState(false)
  const [error, setError] = useState<string>()
  const isPending = isShrinking || set.isPending || remove.isPending

  async function choose(file: File) {
    setIsShrinking(true)
    setError(undefined)
    try {
      set.mutate(await toJpeg(file, 1280, 720))
    } catch (error) {
      setError((error as Error).message)
    }
    setIsShrinking(false)
  }

  return (
    <fieldset className="space-y-2">
      <legend className="text-sm leading-none font-medium">封面</legend>
      {room.has_cover && room.cover && (
        <img
          src={room.cover}
          alt="现在的封面"
          className="mt-2 aspect-video w-full rounded-lg object-cover"
        />
      )}
      <p className="text-sm text-muted-foreground">
        显示在房间列表里，选好后立即生效。没有封面时，直播期间显示直播画面。
      </p>
      <input
        ref={input}
        type="file"
        accept="image/*"
        aria-label="封面图片"
        hidden
        onChange={({ currentTarget }) => {
          const file = currentTarget.files?.[0]
          // The same file can be chosen again
          currentTarget.value = ''
          if (file) void choose(file)
        }}
      />
      <div className="flex gap-2">
        <Button
          type="button"
          variant="outline"
          disabled={isPending}
          onClick={() => input.current?.click()}
        >
          <ImageIcon />
          {isShrinking || set.isPending
            ? '正在上传…'
            : room.has_cover
              ? '更换封面'
              : '选择封面'}
        </Button>
        {room.has_cover && (
          <Button
            type="button"
            variant="ghost"
            disabled={isPending}
            onClick={() => remove.mutate()}
          >
            移除封面
          </Button>
        )}
      </div>
      {error && (
        <p role="alert" className="text-sm text-destructive">
          {error}
        </p>
      )}
    </fieldset>
  )
}
