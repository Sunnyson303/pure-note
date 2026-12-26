// 时间线条目属性：状态、开始、结束。

import { DatePicker } from "./DatePicker";
import { Select } from "./Select";
import { STATUS_OPTIONS, setDate } from "../lib/timeline";
import type { RowProps as RowPropsValue } from "../lib/timeline";

export interface RowPropsComponentProps {
  value: RowPropsValue;
  onChange: (next: RowPropsValue) => void;
  stacked?: boolean;
}

export function RowProps({ value, onChange, stacked }: RowPropsComponentProps) {
  const known = STATUS_OPTIONS.some((option) => option.id === value.status);
  const statusValue = known ? (value.status ?? "") : "";
  const options = [
    { value: "", label: "无状态", render: <span className="chip c-none">无状态</span> },
    ...STATUS_OPTIONS.map((option) => ({
      value: option.id,
      label: option.name,
      render: <span className={`chip c-${option.color}`}>{option.name}</span>,
    })),
  ];
  const changeStatus = (next: string) => {
    const out: RowPropsValue = { ...value };
    if (next) out.status = next;
    else delete out.status;
    onChange(out);
  };
  return (
    <div className={`row-props ${stacked ? "stacked" : ""}`} data-testid="row-props">
      <div className="prop-field">
        <span className="prop-label">状态</span>
        <Select
          value={statusValue}
          options={options}
          onChange={changeStatus}
          label="状态"
          testId="prop-status"
        />
      </div>
      <div className="prop-field">
        <span className="prop-label">开始</span>
        <DatePicker
          value={value.start ?? ""}
          onChange={(next) => onChange(setDate(value, "start", next))}
          testId="prop-start"
          label="开始日期"
        />
      </div>
      <div className="prop-field">
        <span className="prop-label">结束</span>
        <DatePicker
          value={value.end ?? ""}
          onChange={(next) => onChange(setDate(value, "end", next))}
          testId="prop-end"
          label="结束日期"
        />
      </div>
    </div>
  );
}
