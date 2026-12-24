/**
 * @jest-environment jsdom
 */
import '../_tools/before-test'

import { createStore } from '../../renderer/store/store'
import actions from '../../renderer/store/actionCreaters'
import { getOutputTotal, getUnsavedTaskCount } from '../../renderer/store/selectors'
import {
  IImageFile,
  TaskStatus,
  SupportedExt,
  BusyKind,
  ResizeMode,
} from '../../common/types'

const image1: IImageFile = {
  id: '01',
  url: '01.png',
  size: 100,
  ext: SupportedExt.png,
  originalName: 'file.png',
}

const image2: IImageFile = {
  id: '02',
  url: '02.jpg',
  size: 101,
  ext: SupportedExt.jpg,
  originalName: 'file.jpg',
}

test('initial state', () => {
  const store = createStore()

  expect(store.getState().tasks).toEqual([])
})

test('task add', () => {
  const store = createStore()

  store.dispatch(actions.taskAdd([image1, image2]))
  store.dispatch(actions.taskAdd([image1, image2]))

  expect(store.getState().tasks).toEqual([
    {
      id: image1.id,
      image: image1,
      options: {
        color: 128,
        exportExt: SupportedExt.png,
      },
      status: TaskStatus.PENDING,
      saved: false,
    },
    {
      id: image2.id,
      image: image2,
      options: {
        quality: 80,
        exportExt: SupportedExt.jpg,
      },
      status: TaskStatus.PENDING,
      saved: false,
    },
  ])
})

test('task delete', () => {
  const store = createStore()

  store.dispatch(actions.taskAdd([image1, image2]))
  store.dispatch(actions.taskDelete([image2.id, 'notexist']))

  expect(store.getState().tasks).toEqual([
    {
      id: image1.id,
      image: image1,
      options: {
        color: 128,
        exportExt: SupportedExt.png,
      },
      status: TaskStatus.PENDING,
      saved: false,
    },
  ])
})

test('task update options', () => {
  const store = createStore()

  store.dispatch(actions.taskAdd([image1, image2]))
  store.dispatch(actions.taskUpdateOptions(image2.id, {
    exportExt: SupportedExt.jpg,
    color: 8,
  }))
  store.dispatch(actions.taskUpdateOptions('notexist', {
    exportExt: SupportedExt.jpg,
    color: 8,
  }))

  expect(store.getState().tasks).toEqual([
    {
      id: image1.id,
      image: image1,
      options: {
        color: 128,
        exportExt: SupportedExt.png,
      },
      status: TaskStatus.PENDING,
      saved: false,
    },
    {
      id: image2.id,
      image: image2,
      options: {
        color: 8,
        exportExt: SupportedExt.jpg,
      },
      status: TaskStatus.PENDING,
      saved: false,
    },
  ])
})

test('task start', () => {
  const store = createStore()

  store.dispatch(actions.taskAdd([image1, image2]))
  store.dispatch(actions.taskOptimizeStart(image2.id))
  store.dispatch(actions.taskOptimizeStart('notexist'))

  expect(store.getState().tasks).toEqual([
    {
      id: image1.id,
      image: image1,
      options: {
        color: 128,
        exportExt: SupportedExt.png,
      },
      status: TaskStatus.PENDING,
      saved: false,
    },
    {
      id: image2.id,
      image: image2,
      options: {
        quality: 80,
        exportExt: SupportedExt.jpg,
      },
      status: TaskStatus.PROCESSING,
      saved: false,
    },
  ])
})

test('task success', () => {
  const store = createStore()

  store.dispatch(actions.taskAdd([image1, image2]))
  store.dispatch(actions.taskOptimizeSuccess(image2.id, {
    id: '03',
    url: '02.jpg',
    size: 101,
    ext: SupportedExt.jpg,
    originalName: 'file-result.jpg',
  }))
  store.dispatch(actions.taskOptimizeSuccess('notexist', {} as IImageFile))

  expect(store.getState().tasks).toEqual([
    {
      id: image1.id,
      image: image1,
      options: {
        color: 128,
        exportExt: SupportedExt.png,
      },
      status: TaskStatus.PENDING,
      saved: false,
    },
    {
      id: image2.id,
      image: image2,
      options: {
        quality: 80,
        exportExt: SupportedExt.jpg,
      },
      status: TaskStatus.DONE,
      saved: false,
      optimized: {
        id: '03',
        url: '02.jpg',
        size: 101,
        ext: 'jpg',
        originalName: 'file-result.jpg',
      },
    },
  ])

  expect(getUnsavedTaskCount(store.getState())).toBe(1)

  store.dispatch(actions.taskSaved(['03']))
  expect(store.getState().tasks[1].saved).toBe(true)
  expect(getUnsavedTaskCount(store.getState())).toBe(0)

  store.dispatch(actions.taskUpdateOptions(image2.id, {
    exportExt: SupportedExt.jpg,
    quality: 70,
  }))
  expect(store.getState().tasks[1].saved).toBe(false)
  expect(getUnsavedTaskCount(store.getState())).toBe(0)
})

test('task fail', () => {
  const store = createStore()

  store.dispatch(actions.taskAdd([image1, image2]))
  store.dispatch(actions.taskOptimizeFail(image2.id))
  store.dispatch(actions.taskOptimizeFail('notexist'))

  expect(store.getState().tasks).toEqual([
    {
      id: image1.id,
      image: image1,
      options: {
        color: 128,
        exportExt: SupportedExt.png,
      },
      status: TaskStatus.PENDING,
      saved: false,
    },
    {
      id: image2.id,
      image: image2,
      options: {
        quality: 80,
        exportExt: SupportedExt.jpg,
      },
      status: TaskStatus.FAIL,
      saved: false,
    },
  ])
})

test.each(['options', 'format', 'defaults', 'resize', 'clear resize'])(
  '%s changes invalidate the previous saved result immediately',
  (change) => {
    const store = createStore()
    store.dispatch(actions.taskAdd([image1]))
    store.dispatch(actions.taskOptimizeSuccess(image1.id, { ...image1, id: 'result' }))
    store.dispatch(actions.taskSaved(['result']))
    expect(store.getState().tasks[0].saved).toBe(true)

    switch (change) {
      case 'options':
        store.dispatch(actions.taskUpdateOptions(image1.id, { exportExt: SupportedExt.png, color: 8 }))
        break
      case 'format':
        store.dispatch(actions.taskUpdateExport(image1.id, SupportedExt.jpg))
        break
      case 'defaults':
        store.dispatch(actions.optionsApply())
        break
      case 'resize':
        store.dispatch(actions.resizeApply({ enabled: true, mode: ResizeMode.LONG_EDGE, value: 600 }))
        break
      default:
        store.dispatch(actions.resizeClear())
    }

    expect(store.getState().tasks[0]).toMatchObject({ status: TaskStatus.PENDING, saved: false })
    expect(store.getState().tasks[0].optimized).toBeUndefined()
    store.dispatch(actions.taskSaved(['result']))
    expect(store.getState().tasks[0].saved).toBe(false)
  },
)

test('globals', () => {
  const store = createStore()

  store.dispatch(actions.taskDetail('detailId'))

  expect(store.getState().globals.activeId).toBe('detailId')

  store.dispatch(actions.taskDetail(null))

  expect(store.getState().globals.activeId).toBe(null)
})

test('busy operations are counted independently and never go negative', () => {
  const store = createStore()

  store.dispatch(actions.busyChange({ kind: BusyKind.IMPORT, delta: 1 }))
  store.dispatch(actions.busyChange({ kind: BusyKind.IMPORT, delta: 1 }))
  store.dispatch(actions.busyChange({ kind: BusyKind.SAVE, delta: 1 }))
  store.dispatch(actions.busyChange({ kind: BusyKind.IMPORT, delta: -1 }))

  expect(store.getState().globals.busy).toEqual({
    [BusyKind.IMPORT]: 1,
    [BusyKind.SAVE]: 1,
  })

  store.dispatch(actions.busyChange({ kind: BusyKind.IMPORT, delta: -1 }))
  store.dispatch(actions.busyChange({ kind: BusyKind.IMPORT, delta: -1 }))
  store.dispatch(actions.busyChange({ kind: BusyKind.SAVE, delta: -1 }))

  expect(store.getState().globals.busy).toEqual({
    [BusyKind.IMPORT]: 0,
    [BusyKind.SAVE]: 0,
  })
})

test('set globalOptions', () => {
  const store = createStore()

  store.dispatch(actions.defaultOptions({
    ext: SupportedExt.png,
    options: {
      color: 8,
      exportExt: SupportedExt.png,
    },
  }))

  store.dispatch(actions.defaultOptions({
    ext: SupportedExt.jpg,
    options: {
      quality: 60,
      exportExt: SupportedExt.jpg,
    },
  }))

  expect(store.getState().globals.defaultOptions).toEqual({
    gif: { color: 128, exportExt: SupportedExt.gif },
    png: {
      color: 8,
      exportExt: SupportedExt.png,
    },

    jpg: {
      quality: 60,
      exportExt: SupportedExt.jpg,
    },

    webp: {
      quality: 80,
      exportExt: SupportedExt.webp,
    },

    avif: {
      quality: 70,
      exportExt: SupportedExt.avif,
    },

    heic: {
      quality: 80,
      exportExt: SupportedExt.heic,
    },

    bmp: {
      quality: 80,
      exportExt: SupportedExt.jpg,
    },

    pdf: {
      color: 128,
      exportExt: SupportedExt.png,
    },

    raw: {
      quality: 80,
      exportExt: SupportedExt.jpg,
    },
  })

  store.dispatch(actions.taskAdd([image1, image2]))

  expect(store.getState().tasks).toEqual([
    {
      id: image1.id,
      image: image1,
      options: {
        color: 8,
        exportExt: SupportedExt.png,
      },
      status: TaskStatus.PENDING,
      saved: false,
    },
    {
      id: image2.id,
      image: image2,
      options: {
        quality: 60,
        exportExt: SupportedExt.jpg,
      },
      status: TaskStatus.PENDING,
      saved: false,
    },
  ])
})

test('matrix defaults follow the source and destination on import, format change and re-apply', () => {
  const store = createStore()
  store.dispatch(actions.defaultOptions({
    ext: SupportedExt.png, options: { color: 128, exportExt: SupportedExt.jpg },
  }))
  store.dispatch(actions.outputPreferences({
    matrixEnabled: true, qualityMatrix: { png: { jpg: 95, png: 32 } },
  }))
  store.dispatch(actions.taskAdd([image1, image2]))
  const options = () => store.getState().tasks.map((task) => task.options)
  expect(options().map((o) => o.quality)).toEqual([95, 80])
  store.dispatch(actions.taskUpdateExport(image1.id, SupportedExt.png))
  expect(options()[0].color).toBe(32)
  store.dispatch(actions.taskUpdateExport(image1.id, SupportedExt.webp))
  expect(options()[0].quality).toBe(80)
  store.dispatch(actions.optionsApply())
  expect(options()[0].quality).toBe(95)
  store.dispatch(actions.outputPreferences({ matrixEnabled: false }))
  store.dispatch(actions.optionsApply())
  expect(options()[0].quality).toBe(80)
  store.dispatch(actions.outputPreferences({ matrixEnabled: true }))
  store.dispatch(actions.optionsApply())
  expect(options()[0].quality).toBe(95)
})

test('original and output sizes count the same completed results', () => {
  const store = createStore()
  const summary = () => getOutputTotal(store.getState())
  store.dispatch(actions.taskAdd([image1, image2]))
  store.dispatch(actions.taskOptimizeSuccess(image1.id, { ...image1, size: 37 }))
  store.dispatch(actions.taskOptimizeFail(image2.id))
  expect(summary()).toEqual({
    count: 1,
    originalBytes: 100,
    outputBytes: 37,
    total: 2,
  })
  store.dispatch(actions.taskOptimizeSuccess(image2.id, { ...image2, size: 50 }))
  expect(summary()).toEqual({
    count: 2,
    originalBytes: 201,
    outputBytes: 87,
    total: 2,
  })
  store.dispatch(actions.taskUpdateExport(image1.id, SupportedExt.jpg))
  expect(summary()).toEqual({
    count: 1,
    originalBytes: 101,
    outputBytes: 50,
    total: 2,
  })
  store.dispatch(actions.taskDelete([image2.id]))
  expect(summary()).toEqual({
    count: 0,
    originalBytes: 0,
    outputBytes: 0,
    total: 1,
  })
})

test('stopping an animation preview keeps the completed output and its encoding options', () => {
  const store = createStore()
  const gif = { ...image1, ext: SupportedExt.gif, posterUrl: 'source-poster.png' }
  store.dispatch(actions.taskAdd([gif]))
  store.dispatch(actions.taskOptimizeSuccess(gif.id, { ...gif, id: 'optimized' }))
  const completed = store.getState().tasks[0]
  store.dispatch(actions.togglePreview(gif.id))
  const paused = store.getState().tasks[0]
  expect(paused.previewPaused).toBe(true)
  expect(paused.status).toBe(TaskStatus.DONE)
  expect(paused.options).toBe(completed.options)
  expect(paused.optimized).toBe(completed.optimized)
  store.dispatch(actions.taskUpdateExport(gif.id, SupportedExt.gif, true))
  expect(store.getState().tasks[0].options.firstFrameOnly).toBe(true)
  store.dispatch(actions.taskUpdateExport(gif.id, SupportedExt.gif))
  expect(store.getState().tasks[0].options.firstFrameOnly).toBeUndefined()
})

test('declining a static import default preserves animations and applies the mapping to still GIFs', () => {
  const store = createStore()
  store.dispatch(actions.defaultOptions({ ext: SupportedExt.gif, options: { exportExt: SupportedExt.jpg, color: 64 } }))
  store.dispatch(actions.taskAdd([
    { ...image1, ext: SupportedExt.gif, posterUrl: 'poster.png' },
    { ...image2, ext: SupportedExt.gif },
  ], true))
  const [animated, still] = store.getState().tasks
  expect(animated.options).toEqual({ exportExt: SupportedExt.gif, color: 64 })
  expect(still.options).toEqual({ exportExt: SupportedExt.jpg, quality: 80 })
})

test('PDF tasks inherit pdfDpi and pdfWhiteBg preferences and update on optionsApply', () => {
  const store = createStore()
  const pdfPage: IImageFile = {
    id: 'pdf-p0',
    url: 'doc.pdf',
    size: 512,
    ext: SupportedExt.pdf,
    originalName: 'doc_p01.pdf',
    pageIndex: 0,
    pageCount: 2,
    sourceId: 'pdf-src',
  }

  store.dispatch(actions.taskAdd([pdfPage]))
  expect(store.getState().tasks[0].options).toEqual({
    exportExt: SupportedExt.png,
    color: 128,
    pdfDpi: 150,
    pdfWhiteBg: true,
  })

  store.dispatch(actions.outputPreferences({ pdfDpi: 300, pdfWhiteBg: false }))
  store.dispatch(actions.optionsApply())
  expect(store.getState().tasks[0].options).toEqual({
    exportExt: SupportedExt.png,
    color: 128,
    pdfDpi: 300,
    pdfWhiteBg: false,
  })
})

test('hdrPreview defaults to true and updates via outputPreferences', () => {
  const store = createStore()
  expect(store.getState().globals.outputPreferences.hdrPreview).toBe(true)
  store.dispatch(actions.outputPreferences({ hdrPreview: false }))
  expect(store.getState().globals.outputPreferences.hdrPreview).toBe(false)
  store.dispatch(actions.outputPreferences({ hdrPreview: true }))
  expect(store.getState().globals.outputPreferences.hdrPreview).toBe(true)
})

test('SDR mapping respects task settings and does not invalidate SDR inputs or preserved HDR', () => {
  const store = createStore()
  const raw = { ...image1, ext: SupportedExt.raw }
  const hdr = {
    ...image2, id: 'hdr', isHdr: true, ext: SupportedExt.heic,
  }
  store.dispatch(actions.taskAdd([raw, image2, hdr]))
  store.dispatch(actions.taskUpdateOptions(raw.id, { exportExt: SupportedExt.jpg, quality: 91 }))
  store.dispatch(actions.taskOptimizeSuccess(raw.id, image2))
  store.dispatch(actions.taskOptimizeSuccess(image2.id, image2))
  store.dispatch(actions.taskOptimizeSuccess(hdr.id, hdr))
  const before = store.getState().tasks
  store.dispatch(actions.outputPreferences({ vividHdr: true }))
  const [changed, unchanged, preserved] = store.getState().tasks
  expect(changed.status).toBe(TaskStatus.PENDING)
  expect(changed.optimized).toBeUndefined()
  expect(changed.options).toEqual({ exportExt: SupportedExt.jpg, quality: 91, vividHdr: true })
  expect(unchanged).toBe(before[1])
  expect(preserved).toBe(before[2])
  store.dispatch(actions.taskUpdateExport(hdr.id, SupportedExt.jpg))
  expect(store.getState().tasks[2].options.vividHdr).toBe(true)
  store.dispatch(actions.outputPreferences({ hdrPreview: false }))
  expect(store.getState().tasks[0]).toBe(changed)
  store.dispatch(actions.outputPreferences({ vividHdr: false }))
  expect(store.getState().tasks[0].options.vividHdr).toBeUndefined()
})
