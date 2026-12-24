import React from 'react'
import __ from '../../locales'

import './HDRMappingPicker.less'

interface IProps {
  vivid: boolean
  onChange(vivid: boolean): void
}

export default function HDRMappingPicker({ vivid, onChange }: IProps) {
  return (
    <fieldset className="hdr-mapping">
      <legend>{__('hdr_mapping')}</legend>
      <div className="hdr-choices">
        {[false, true].map((value) => {
          const mode = value ? 'vivid' : 'natural'
          return (
            <label key={mode} htmlFor={`hdr-${mode}`}>
              <input
                id={`hdr-${mode}`}
                type="radio"
                name="hdr-mapping"
                value={mode}
                checked={vivid === value}
                onChange={() => onChange(value)}
              />
              <span className="hdr-card">
                <span className={`hdr-example hdr-${mode}`} aria-hidden="true" />
                <span className="hdr-title">{__(value ? 'hdr_vivid' : 'hdr_natural')}</span>
              </span>
            </label>
          )
        })}
      </div>
      <p aria-live="polite">{__(vivid ? 'hdr_vivid_hint' : 'hdr_natural_hint')}</p>
    </fieldset>
  )
}
