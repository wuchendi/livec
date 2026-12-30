import type { ReactElement, ReactNode } from 'react'
import { useState } from 'react'
import { Button } from './ui/button'
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from './ui/dialog'

interface Props {
  /** The button that opens the form, unless the parent does. */
  trigger?: ReactElement
  isOpen: boolean
  onOpenChange: (isOpen: boolean) => void
  title: string
  action: string
  onSubmit: (data: FormData) => Promise<unknown>
  children: ReactNode
}

/** A form that closes once it is saved. A failure is reported by the query client and keeps it open. */
export function FormDialog({
  trigger,
  isOpen,
  onOpenChange,
  title,
  action,
  onSubmit,
  children,
}: Props) {
  const [isPending, setIsPending] = useState(false)

  async function save(data: FormData) {
    setIsPending(true)
    await onSubmit(data).then(
      () => onOpenChange(false),
      () => {},
    )
    setIsPending(false)
  }

  return (
    <Dialog open={isOpen} onOpenChange={onOpenChange}>
      {trigger && <DialogTrigger render={trigger} />}
      {/* Scrolls when it is higher than the window */}
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto">
        <form
          className="contents"
          onSubmit={(event) => {
            event.preventDefault()
            void save(new FormData(event.currentTarget))
          }}
        >
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
          </DialogHeader>
          {children}
          <DialogFooter>
            <Button type="submit" disabled={isPending}>
              {action}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
