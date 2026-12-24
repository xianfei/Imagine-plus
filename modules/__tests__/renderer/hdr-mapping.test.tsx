/** @jest-environment jsdom */
import React from 'react'
import ReactDOM from 'react-dom'
import { act } from 'react-dom/test-utils'
import __, { setup } from '../../locales'
import HDRMappingPicker from '../../renderer/components/HDRMappingPicker'

jest.mock('../../renderer/components/HDRMappingPicker.less', () => ({}))

test.each(['zh', 'en'])('selecting an HDR example changes the description (%s)', (locale) => {
  setup(locale)
  const root = document.createElement('div')
  document.body.appendChild(root)
  const onChange = jest.fn((vivid: boolean) => {
    ReactDOM.render(<HDRMappingPicker vivid={vivid} onChange={onChange} />, root)
  })
  try {
    act(() => { onChange(false) })
    const examples = root.querySelectorAll<HTMLElement>('.hdr-example')
    const selected = () => root.querySelector<HTMLInputElement>('input:checked')?.value
    const hint = () => root.querySelector('[aria-live]')?.textContent
    expect(selected()).toBe('natural')
    expect(hint()).toBe(__('hdr_natural_hint'))
    act(() => { examples[1].click() })
    expect(selected()).toBe('vivid')
    expect(hint()).toBe(__('hdr_vivid_hint'))
    act(() => { examples[0].click() })
    expect(selected()).toBe('natural')
    expect(hint()).toBe(__('hdr_natural_hint'))
  } finally {
    act(() => { ReactDOM.unmountComponentAtNode(root) })
    root.remove()
  }
})
