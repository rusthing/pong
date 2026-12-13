import { configureNavComponents } from "@/components/layout/nav";
import { isRegisteredComponent } from "@/pages/registry";

/** 侧栏与命令面板只按 pong 自己的 registry 判断可导航页面。 */
configureNavComponents(isRegisteredComponent);
