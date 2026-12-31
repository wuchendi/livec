import { useState } from 'react'
import { toast } from 'sonner'
import { LoadError } from '@/shared/components/load-error'
import { Button } from '@/shared/components/ui/button'
import { Label } from '@/shared/components/ui/label'
import { Textarea } from '@/shared/components/ui/textarea'
import { useSaveWordsMutation, useWordsQuery } from './api'

/** The whole list in one field, one word per line. */
export function BlockedWords() {
  const { data, error, refetch } = useWordsQuery()
  const save = useSaveWordsMutation()
  // Missing until something is changed
  const [draft, setDraft] = useState<string>()
  if (!data) {
    return (
      error && (
        <LoadError title="屏蔽词加载失败" error={error} onRetry={refetch} />
      )
    )
  }
  const text = draft ?? data.words.join('\n')
  const words = text
    .split('\n')
    .map((word) => word.trim())
    .filter(Boolean)
  return (
    <form
      className="space-y-2"
      onSubmit={(event) => {
        event.preventDefault()
        save.mutate(words, {
          onSuccess: () => {
            setDraft(undefined)
            toast.success('屏蔽词已保存')
          },
        })
      }}
    >
      <Label htmlFor="blocked-words">屏蔽词</Label>
      <Textarea
        id="blocked-words"
        className="max-h-[60dvh] min-h-40"
        value={text}
        onChange={(event) => setDraft(event.target.value)}
        readOnly={save.isPending}
        placeholder="每行一个词"
        autoComplete="off"
        spellCheck={false}
      />
      <p className="text-sm text-muted-foreground">
        每行一个词。包含屏蔽词的消息、房间名称和简介、会议名称都会被拒绝，不区分大小写、全角半角和空格。短词出现在较长的词里也会被拒绝。
      </p>
      <div className="flex items-center justify-between">
        <span className="text-sm text-muted-foreground">
          共 {words.length} 个词
        </span>
        <Button type="submit" size="sm" disabled={save.isPending}>
          保存
        </Button>
      </div>
    </form>
  )
}
