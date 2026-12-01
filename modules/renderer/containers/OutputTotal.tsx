import React from 'react'
import { useSelector } from 'react-redux'
import { IState } from '../../common/types'
import { size } from '../../common/utils'
import __ from '../../locales'
import { getOutputTotal } from '../store/selectors'

export default function OutputTotal() {
  const summary = useSelector((state: IState) => (
    state.globals.outputPreferences.showOutputTotal ? getOutputTotal(state) : null
  ))
  if (!summary) return null
  return (
    <footer className="output-total">
      {__(
        'output_total',
        summary.count,
        summary.total,
        size(summary.originalBytes).join(' '),
        size(summary.outputBytes).join(' '),
      )}
    </footer>
  )
}
