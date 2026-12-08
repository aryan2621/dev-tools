import { test } from 'node:test'
import assert from 'node:assert/strict'
import { cleanUrl, isTrackingImage } from '../src/shared/trackers.ts'

test('cleanUrl strips tracking params only', () => {
  assert.equal(cleanUrl('https://a.com/p?id=1&utm_source=x&fbclid=y'), 'https://a.com/p?id=1')
  assert.equal(cleanUrl('https://a.com/p?id=1'), 'https://a.com/p?id=1')
  assert.equal(cleanUrl('not a url'), 'not a url')
})

test('isTrackingImage detects pixels and tracker hosts', () => {
  assert.equal(isTrackingImage('https://a.com/x.png', '1', '1'), true)
  assert.equal(isTrackingImage('https://a.com/x.png', '0', null), true)
  assert.equal(isTrackingImage('https://x.list-manage.com/track/open.php', null, null), true)
  assert.equal(isTrackingImage('https://a.com/logo.png', '200', '50'), false)
})
