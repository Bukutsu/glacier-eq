export type ReportLevel = "Info" | "Warn" | "Error";
export type ReportToast = "success" | "info" | "error" | null;
export type ReportSource = "UI" | "Worker" | "HID" | "AutoEQ" | "Device";
export type ConnectionNotice = { state: "connected" | "disconnected"; name?: string };

export interface StatusReport {
  level: ReportLevel;
  message: string;
  toastType?: ReportToast;
  source?: ReportSource;
  statusText?: string;
  connection?: ConnectionNotice;
}

export type ReportStatus = (status: StatusReport) => void;
