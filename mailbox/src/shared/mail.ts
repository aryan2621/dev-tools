export type Account = { id: number; email: string; name: string | null }

export type MessageRow = {
  id: number
  account_id: number
  account_email: string
  uid: number
  thread_id: string
  message_id: string | null
  refs: string | null
  subject: string
  from_addr: string
  to_addr: string
  date: number
  snippet: string
  seen: number
  flagged: number
  pinned: number
  labels: string[]
  snoozed_until: number | null
  remind_at: number | null
  attachments: AttachmentMeta[]
  from_email: string | null
  has_attach: number
  unsub: string | null
  unsub_post: number
  ics?: string | null
  text?: string
  html?: string | null
  cnt?: number
}

export type AttachmentMeta = { name: string; mime: string; size: number }

export type View = 'inbox' | 'sent' | 'drafts' | 'starred' | 'pinned' | 'snoozed' | 'all' | 'screener' | `label:${string}`

export type MoveTarget = 'trash' | 'spam'

export type Draft = {
  accountId: number
  to: string
  cc?: string
  subject: string
  text: string
  inReplyTo?: string
  references?: string
  attachments?: Attachment[]
  calendar?: string
  draftMessageId?: string
  remindDays?: number
}

export type Attachment = { name: string; mime: string; dataB64: string }
export type Template = { id: number; name: string; subject: string; text: string }

export type Settings = { undoSeconds: string; ollamaModel: string; screener: string; downloadAll: string; aiProvider: string; aiModel: string; notify: string }
export type PendingSend = {
  id: number
  accountId: number
  to: string
  subject: string
  sendAt: number
  error: string | null
}

export type Rule = { id: number; field: 'from' | 'subject' | 'text' | 'has_attachment' | 'list' | 'label'; contains: string; action: string }

export type AiKind = 'summary' | 'reply'

export type Invite = {
  uid: string
  summary: string
  start: string
  startMs: number | null
  end: string
  organizer: string
  sequence: number
}

export function replySubject(subject: string): string {
  return /^re:/i.test(subject.trim()) ? subject : `Re: ${subject}`
}

export function replyHeaders(msg: Pick<MessageRow, 'message_id' | 'refs'>): {
  inReplyTo?: string
  references?: string
} {
  if (!msg.message_id) return {}
  return {
    inReplyTo: msg.message_id,
    references: [msg.refs, msg.message_id].filter(Boolean).join(' ')
  }
}
