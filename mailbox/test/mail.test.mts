import { test } from 'node:test'
import assert from 'node:assert/strict'
import { replyHeaders, replySubject } from '../src/shared/mail.ts'

test('replySubject adds Re: once', () => {
  assert.equal(replySubject('Lunch'), 'Re: Lunch')
  assert.equal(replySubject('RE: Lunch'), 'RE: Lunch')
})

test('replyHeaders chains references', () => {
  assert.deepEqual(replyHeaders({ message_id: '<b>', refs: '<a>' }), {
    inReplyTo: '<b>',
    references: '<a> <b>'
  })
  assert.deepEqual(replyHeaders({ message_id: '<b>', refs: null }), {
    inReplyTo: '<b>',
    references: '<b>'
  })
  assert.deepEqual(replyHeaders({ message_id: null, refs: null }), {})
})
