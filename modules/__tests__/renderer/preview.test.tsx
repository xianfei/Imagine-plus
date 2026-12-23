/**
 * @jest-environment jsdom
 */
import React from 'react'
import ReactDOM from 'react-dom'
import { act } from 'react-dom/test-utils'
import { imagineAPI } from '../../bridge/web'
import { IImageFile, IOptimizeOptions, SupportedExt } from '../../common/types'
import usePreview from '../../renderer/components/usePreview'

jest.mock('../../bridge/web', () => ({ imagineAPI: { preview: jest.fn() } }))

const preview = imagineAPI.preview as jest.Mock
const image: IImageFile = {
  id: 'a', url: 'a.pdf', ext: SupportedExt.pdf, originalName: 'original.pdf', size: 200,
}
const options: IOptimizeOptions = { pdfDpi: 150 }
let root: HTMLDivElement

function Card({ file, small, settings }: { file: IImageFile, small: boolean, settings: IOptimizeOptions }) {
  const src = usePreview(file, settings, true, small)
  return <span>{src}</span>
}

function render(file: IImageFile, small = true, settings = options) {
  act(() => {
    ReactDOM.render(<Card file={file} small={small} settings={settings} />, root)
  })
}

beforeEach(() => {
  root = document.createElement('div')
  jest.useFakeTimers()
  preview.mockReset()
})

afterEach(() => {
  act(() => { ReactDOM.unmountComponentAtNode(root) })
  jest.useRealTimers()
})

test('a late thumbnail cannot replace another page or full-size comparison', async () => {
  let finish!: (url: string) => void
  preview.mockImplementationOnce(() => new Promise<string>((resolve) => { finish = resolve }))
  render(image)
  act(() => { jest.advanceTimersByTime(80) })
  expect(preview).toHaveBeenCalledWith({ image, options }, true)
  preview.mockResolvedValueOnce('page2-full.png')
  render({ ...image, id: 'b' }, false)
  await act(async () => { jest.advanceTimersByTime(1) })
  expect(root.textContent).toBe('page2-full.png')
  await act(async () => { finish('old.png') })
  expect(root.textContent).toBe('page2-full.png')
})

test('PDF preview keys track raster changes but ignore encoder quality', async () => {
  preview.mockResolvedValueOnce('150.png').mockResolvedValueOnce('300.png')
  render(image, false)
  await act(async () => { jest.advanceTimersByTime(1) })
  render(image, false, { ...options, quality: 40 })
  expect(root.textContent).toBe('150.png')
  render(image, false, { pdfDpi: 300 })
  await act(async () => { jest.advanceTimersByTime(1) })
  expect(root.textContent).toBe('300.png')
  expect(preview).toHaveBeenCalledTimes(2)
})

test('a fast scroll cancels pending work and animation posters keep their own URL', () => {
  render(image)
  render({ ...image, posterUrl: 'poster.png', ext: SupportedExt.gif })
  act(() => { jest.advanceTimersByTime(100) })
  expect(root.textContent).toBe('poster.png')
  expect(preview).not.toHaveBeenCalled()
})
