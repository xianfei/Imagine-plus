import React, { PureComponent, ChangeEvent } from 'react'
import classnames from 'classnames'
import { Empty, SupportedExt, supportsAnimation } from '../../common/types'
import __ from '../../locales'
import { confirmAnimationLoss } from '../../bridge/web'
import Select from './Select'

import './TargetTypeSelect.less'

interface ITargetTypeSelectProps {
  className?: string
  sourceExt: SupportedExt
  targetExt: SupportedExt
  animated?: boolean
  firstFrameOnly?: boolean
  onChange: (ext: SupportedExt, firstFrameOnly?: boolean) => void
}

class TargetTypeSelect extends PureComponent<ITargetTypeSelectProps, Empty> {
  handleChange = async (e: ChangeEvent<HTMLSelectElement>) => {
    const [value, mode] = e.target.value.split('/')
    const ext = value as SupportedExt
    const still = mode === 'still'
    if (this.props.animated && (still || !supportsAnimation(ext))) {
      if (!await confirmAnimationLoss(__('discard_animation', ext.toUpperCase()))) return
    }
    this.props.onChange(ext, still)
  }

  render() {
    const { className } = this.props
    let { targetExt } = this.props

    if (targetExt === SupportedExt.bmp || targetExt === SupportedExt.raw) {
      targetExt = SupportedExt.jpg
    } else if (targetExt === SupportedExt.pdf) {
      targetExt = SupportedExt.png
    }

    return (
      <Select
        className={classnames('select-ext-type', `format-${targetExt}`, className)}
        value={this.props.firstFrameOnly ? `${targetExt}/still` : targetExt}
        onChange={this.handleChange}
      >
        <option value={SupportedExt.png}>
          To PNG
        </option>
        <option value={SupportedExt.gif}>To GIF</option>
        <option value={SupportedExt.jpg}>To JPG</option>
        <option value={SupportedExt.webp}>To WebP</option>
        <option value={SupportedExt.avif}>To AVIF</option>
        <option value={SupportedExt.heic}>To HEIC</option>
        {this.props.animated && (
          <optgroup label={__('first_frame_only')}>
            {[SupportedExt.png, SupportedExt.webp, SupportedExt.gif, SupportedExt.avif].map((ext) => (
              <option key={ext} value={`${ext}/still`}>{__('still_format', ext.toUpperCase())}</option>
            ))}
          </optgroup>
        )}
      </Select>
    )
  }
}

export default TargetTypeSelect
