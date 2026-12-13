/** 旧图标名到 lucide 的集中映射；只保留 alarm 实际使用的图标。 */
import {
  Activity, AlertCircle, AlertTriangle, Network, ArrowLeftRight, Bell, BellOff,
  CheckCircle2, CheckCheck, Clock3, Code2, SlidersHorizontal, LayoutDashboard, Expand,
  FileSearch, FlaskConical, Gauge, Layers, ListTree, Palette, Pencil,
  Plus, RefreshCw, Rss, Send, Server, Settings2, ShieldAlert, Trash2, XCircle,
} from "lucide-react";
import type { LucideProps } from "lucide-react";

function icon(Component: typeof Bell) {
  return function Icon(props: LucideProps) {
    return <Component size={14} strokeWidth={1.8} {...props} />;
  };
}

export const AlertOutlined = icon(AlertTriangle);
export const ApartmentOutlined = icon(Network);
export const ApiOutlined = icon(Code2);
export const BgColorsOutlined = icon(Palette);
export const CheckCircleOutlined = icon(CheckCircle2);
export const CloseCircleOutlined = icon(XCircle);
export const CompressOutlined = icon(ListTree);
export const ControlOutlined = icon(SlidersHorizontal);
export const DashboardOutlined = icon(LayoutDashboard);
export const DeleteOutlined = icon(Trash2);
export const DeploymentUnitOutlined = icon(Server);
export const DownOutlined = icon(Clock3);
export const EditOutlined = icon(Pencil);
export const ExpandOutlined = icon(Expand);
export const ExperimentOutlined = icon(FlaskConical);
export const FileSearchOutlined = icon(FileSearch);
export const MutedOutlined = icon(BellOff);
export const PartitionOutlined = icon(ListTree);
export const PlusOutlined = icon(Plus);
export const ReloadOutlined = icon(RefreshCw);
export const SendOutlined = icon(Send);
export const SettingOutlined = icon(Settings2);
export const StopOutlined = icon(AlertCircle);
export const SwapOutlined = icon(ArrowLeftRight);
export const WarningOutlined = icon(AlertTriangle);
export const CheckOutlined = icon(CheckCheck);
export const ActivityOutlined = icon(Activity);
export const BellOutlined = icon(Bell);
export const GaugeOutlined = icon(Gauge);
export const LayersOutlined = icon(Layers);
export const RssOutlined = icon(Rss);
export const ShieldOutlined = icon(ShieldAlert);
