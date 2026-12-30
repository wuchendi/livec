import { SparklesIcon } from 'lucide-react'
import { useState } from 'react'
import { Button } from '@/shared/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from '@/shared/components/ui/dialog'
import { EffectsPanel } from './effects-panel'
import { Preview } from './preview'
import { SoundTest } from './sound-test'
import type { Outputs } from './start-effects'
import { useSettings } from './storage'
import { useOwnOutputs } from './use-own-outputs'

interface Props {
  /**
   * Of the running capture. Without one, the dialog opens camera and microphone itself. This is decided when it opens,
   * so it never opens them because a capture ended.
   */
  outputs?: Outputs
  isDisabled?: boolean
}

export function EffectsDialog({ outputs, isDisabled }: Props) {
  const [isOpen, setIsOpen] = useState(false)
  const [isOwn, setIsOwn] = useState(false)
  const own = useOwnOutputs(isOpen && isOwn)
  const [settings, changeSettings] = useSettings()
  const shown = isOwn ? own.outputs : outputs
  const { picture, sound } = shown ?? {}
  return (
    <Dialog
      open={isOpen}
      onOpenChange={(isOpen) => {
        if (isOpen) setIsOwn(!outputs)
        setIsOpen(isOpen)
      }}
    >
      <DialogTrigger
        render={
          <Button variant="outline" disabled={isDisabled}>
            <SparklesIcon />
            美颜与声音
          </Button>
        }
      />
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto sm:max-w-3xl">
        <DialogHeader>
          <DialogTitle>美颜与声音</DialogTitle>
        </DialogHeader>
        <div className="grid gap-4 sm:grid-cols-2">
          {/* Stays in view above the controls of a phone */}
          <div className="sticky -top-4 z-10 space-y-3 self-start bg-popover py-2">
            {picture && (
              <Preview
                label="特效预览"
                track={picture.track}
                notice={shown?.notice}
              />
            )}
            {own.error ? (
              <p role="alert" className="text-sm text-destructive">
                {own.error}
              </p>
            ) : (
              !shown && (
                <p role="status" className="text-sm text-muted-foreground">
                  {isOwn
                    ? '正在准备画面和声音…'
                    : '摄像头和麦克风现在没有打开。'}
                </p>
              )
            )}
            {sound && <SoundTest track={sound} />}
            {shown && !sound && (
              <p role="status" className="text-sm text-destructive">
                {isOwn ? '没有找到麦克风。' : '麦克风现在没有打开。'}
              </p>
            )}
          </div>
          <EffectsPanel
            settings={settings}
            onChange={changeSettings}
            hasPicture={!shown || !!picture}
            hasSound={!shown || !!sound}
          />
        </div>
      </DialogContent>
    </Dialog>
  )
}
