import assert from 'node:assert/strict'
import test from 'node:test'

import {
  FILE_ROW_SLOT_HEIGHT,
  computeRowMetricsUpdate,
  computeScrollIntoViewTop,
  computeSpacerHeights,
  computeVirtualRange,
  effectiveRowSlotHeight
} from '../src/sftpVirtualScroll.ts'

test('hidden pane measurement preserves existing row and parent metrics', () => {
  const current = { rowSlotHeight: 29, parentRowSlotHeight: 31 }
  const next = computeRowMetricsUpdate(current, {
    bodyClientHeight: 0,
    firstRowHeight: 0,
    firstRowMarginTop: 0,
    firstRowMarginBottom: 0,
    measuredRowStep: 0,
    hasParentRow: false,
    parentHeight: 0,
    parentMarginTop: 0,
    parentMarginBottom: 0,
    hasOrdinaryRow: false
  })
  assert.deepEqual(next, current)
})

test('parent-only directory updates sticky parent height without clobbering row slot height', () => {
  const current = { rowSlotHeight: 29, parentRowSlotHeight: 0 }
  const next = computeRowMetricsUpdate(current, {
    bodyClientHeight: 400,
    firstRowHeight: 0,
    firstRowMarginTop: 0,
    firstRowMarginBottom: 0,
    measuredRowStep: 0,
    hasParentRow: true,
    parentHeight: 27,
    parentMarginTop: 2,
    parentMarginBottom: 2,
    hasOrdinaryRow: false
  })
  assert.deepEqual(next, { rowSlotHeight: 29, parentRowSlotHeight: 31 })
})

test('zero-height ordinary rows keep previous valid slot height and missing parent resets sticky height', () => {
  const current = { rowSlotHeight: 29, parentRowSlotHeight: 31 }
  const next = computeRowMetricsUpdate(current, {
    bodyClientHeight: 400,
    firstRowHeight: 0,
    firstRowMarginTop: 2,
    firstRowMarginBottom: 2,
    measuredRowStep: 0,
    hasParentRow: false,
    parentHeight: 0,
    parentMarginTop: 0,
    parentMarginBottom: 0,
    hasOrdinaryRow: true
  })
  assert.deepEqual(next, { rowSlotHeight: 29, parentRowSlotHeight: 0 })
})

test('multi-row step measurement takes precedence over height plus gap fallback', () => {
  const current = { rowSlotHeight: 40, parentRowSlotHeight: 0 }
  const next = computeRowMetricsUpdate(current, {
    bodyClientHeight: 500,
    firstRowHeight: 27,
    firstRowMarginTop: 2,
    firstRowMarginBottom: 2,
    measuredRowStep: 29.5,
    hasParentRow: true,
    parentHeight: 27,
    parentMarginTop: 2,
    parentMarginBottom: 2,
    hasOrdinaryRow: true
  })
  assert.deepEqual(next, { rowSlotHeight: 29.5, parentRowSlotHeight: 31 })
})

test('range, spacers, and scrollIntoView share the fallback slot height when stored metric is nonpositive', () => {
  for (const invalidSlot of [0, -10, Number.NaN]) {
    assert.equal(effectiveRowSlotHeight(invalidSlot), FILE_ROW_SLOT_HEIGHT)
    const range = computeVirtualRange({
      count: 200,
      rowSlotHeight: invalidSlot,
      parentSlotHeight: 31,
      scrollTop: 31 + 50 * FILE_ROW_SLOT_HEIGHT,
      viewportHeight: 400
    })
    assert.deepEqual(range, { start: 40, end: 70 })

    const spacers = computeSpacerHeights(200, range, invalidSlot)
    assert.deepEqual(spacers, {
      top: 40 * FILE_ROW_SLOT_HEIGHT,
      bottom: 130 * FILE_ROW_SLOT_HEIGHT
    })

    assert.equal(
      computeScrollIntoViewTop({
        index: 100,
        rowSlotHeight: invalidSlot,
        parentSlotHeight: 31,
        scrollTop: 0,
        viewportHeight: 400
      }),
      31 + 101 * FILE_ROW_SLOT_HEIGHT - 400
    )
  }
})

test('lumen row dimensions keep total virtual height and sticky scroll alignment consistent', () => {
  const count = 120
  const rowSlotHeight = 29
  const parentSlotHeight = 31
  const range = computeVirtualRange({
    count,
    rowSlotHeight,
    parentSlotHeight,
    scrollTop: 1500,
    viewportHeight: 500
  })
  const spacers = computeSpacerHeights(count, range, rowSlotHeight)
  const totalRowHeight = spacers.top + (range.end - range.start) * rowSlotHeight + spacers.bottom
  assert.equal(totalRowHeight, count * rowSlotHeight)

  assert.equal(
    computeScrollIntoViewTop({
      index: 10,
      rowSlotHeight,
      parentSlotHeight,
      scrollTop: 500,
      viewportHeight: 400
    }),
    10 * rowSlotHeight
  )
})
