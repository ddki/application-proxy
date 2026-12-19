import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { Pencil, Trash2 } from "lucide-react"
import { Button } from "@/components/ui/button"

export function RowActions({ label, busy, onEdit, onDelete }: {
  label: string
  busy: boolean
  onEdit: () => void
  onDelete: () => void
}) {
  return <div className="flex gap-1 text-muted-foreground">
    <Tooltip>
      <TooltipTrigger render={<Button variant="ghost" size="icon" className="hover:bg-primary/8 hover:text-primary"
      disabled={busy} aria-label={"编辑" + label} onClick={onEdit}><Pencil /></Button> } />
      <TooltipContent>编辑</TooltipContent>
    </Tooltip>
    <Tooltip>
      <TooltipTrigger render={<Button variant="ghost" size="icon" className="hover:bg-destructive/8 hover:text-destructive"
      disabled={busy} aria-label={"删除" + label} onClick={onDelete}><Trash2 /></Button> } />
      <TooltipContent>删除</TooltipContent>
    </Tooltip>
  </div>
}
