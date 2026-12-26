---
name: 赛博仓鼠 CyberHamster
description: macOS 与 Windows 上用于收藏、整理和查找链接的桌面应用
colors:
  accent: "#674ae4"
  deep: "#5737d3"
  tint: "#ede9fe"
  selected: "#eae6fc"
  selected-ink: "#5c3cda"
  danger: "#be3846"
  star: "#ffbb45"
  ink: "#222331"
  sub: "#56596b"
  muted: "#6b6c7d"
  line: "#e8e8f0"
  soft: "#f6f6fa"
  sidebar: "#f7f7fb"
  surface: "#ffffff"
  tag: "#f2f1fa"
  tag-ink: "#5d577a"
  knowledge: "#578dec"
  development: "#9578e7"
  design: "#e580a1"
  media: "#ef995b"
  writing: "#46b3a5"
  lifestyle: "#7fb45f"
  tools: "#dfa636"
  uncategorized: "#9c9eb4"
typography:
  headline:
    fontFamily: "-apple-system, BlinkMacSystemFont, 'PingFang SC', 'Helvetica Neue', sans-serif"
    fontSize: "25px"
    fontWeight: 660
    lineHeight: 1.5
    letterSpacing: "-0.55px"
  welcome:
    fontFamily: "-apple-system, BlinkMacSystemFont, 'PingFang SC', 'Helvetica Neue', sans-serif"
    fontSize: "23px"
    fontWeight: 620
    lineHeight: 1.42
    letterSpacing: "-0.5px"
  title:
    fontFamily: "-apple-system, BlinkMacSystemFont, 'PingFang SC', 'Helvetica Neue', sans-serif"
    fontSize: "16px"
    fontWeight: 600
    lineHeight: 1.48
    letterSpacing: "-0.18px"
  body:
    fontFamily: "-apple-system, BlinkMacSystemFont, 'PingFang SC', 'Helvetica Neue', sans-serif"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.5
  label:
    fontFamily: "-apple-system, BlinkMacSystemFont, 'PingFang SC', 'Helvetica Neue', sans-serif"
    fontSize: "12px"
    fontWeight: 400
    lineHeight: 1.5
rounded:
  tag: "5px"
  icon: "7px"
  control: "8px"
  search: "9px"
  card: "14px"
  popup: "16px"
  dialog: "19px"
spacing:
  inline: "6px"
  stack: "8px"
  inset: "15px"
  column: "18px"
  row: "21px"
  gap: "34px"
components:
  button-primary:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.surface}"
    rounded: "{rounded.control}"
    height: "36px"
    padding: "0 15px"
  button-primary-hover:
    backgroundColor: "{colors.deep}"
  button-secondary:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    rounded: "{rounded.control}"
    height: "36px"
    padding: "0 15px"
  button-destructive:
    backgroundColor: "{colors.danger}"
    textColor: "{colors.surface}"
    rounded: "{rounded.control}"
    height: "36px"
    padding: "0 15px"
  button-icon:
    textColor: "{colors.muted}"
    rounded: "{rounded.icon}"
    size: "30px"
  search:
    backgroundColor: "{colors.soft}"
    textColor: "{colors.ink}"
    rounded: "{rounded.search}"
    height: "35px"
    padding: "0 10px 0 12px"
  url-field:
    backgroundColor: "{colors.surface}"
    rounded: "{rounded.card}"
    height: "55px"
    padding: "6px 6px 6px 17px"
  nav-selected:
    backgroundColor: "{colors.selected}"
    textColor: "{colors.selected-ink}"
    rounded: "{rounded.control}"
    height: "37px"
    padding: "0 12px"
  tag:
    backgroundColor: "{colors.tag}"
    textColor: "{colors.tag-ink}"
    typography: "{typography.label}"
    rounded: "{rounded.tag}"
    height: "23px"
    padding: "0 7px"
  bookmark:
    rounded: "{rounded.card}"
    textColor: "{colors.ink}"
    backgroundColor: "{colors.surface}"
  switch-on:
    width: "32px"
    height: "19px"
    padding: "2px"
    backgroundColor: "{colors.accent}"
---

# 赛博仓鼠 CyberHamster 设计系统

## Overview

**Creative North Star: "安静的个人收藏夹"**

两端都采用两栏布局。macOS 使用覆盖式标题栏，Windows 保留系统标题栏。左侧帮助用户定位收藏，右侧让标题、来源和封面一眼可辨。

第一次收藏时，暖橙色仓鼠抱着紫色文件夹，下面就是网址输入框。有了收藏后，仓鼠缩回侧栏标志，主区留给网页内容。

**Key Characteristics:**

- 浅灰侧栏与白色主区用细线分隔。
- 紫色标示主操作、当前位置和键盘焦点。
- 分类用彩色文件夹，标签用浅灰紫底。

## Colors

主按钮悬停时加深紫色。当前导航行用浅紫底和较粗的紫色文字，文件夹保留分类色。金黄表示已加星，红色用于报错和确认删除。

侧栏依次用蓝、紫、粉、橙、青、绿、金、灰表示知识学习、开发技术、设计灵感、影音娱乐、阅读写作、生活方式、实用工具和未分类。自定义分类按顺序循环用色。

## Typography

采用系统字体，macOS 中文优先用苹方，Windows 中文使用微软雅黑，计数用等宽数字。分区标题最醒目，卡片标题最多两行，列表标题单行省略。来源、日期和标签用小号字，详情中保留完整标题。

## Layout

侧栏宽 226px，导航和结果独立滚动。窗口宽度不超过 970px 时侧栏缩至 201px，主区左右留白缩至 23px。高度不超过 670px 时缩短导航行、工具栏并缩小插图。

网格按主区宽度排版。小于 816px 用两列，816–1170px 用三列，更宽时按最小列宽 270px 自动排布。收起侧栏后按新的可用宽度重新计算。

## Elevation & Depth

列表用分隔线。卡片静置时只有细边框和极浅阴影，悬停时边框与阴影加深。剪贴板提醒独立浮起，对话框叠加半透明遮罩。

## Shapes

标签圆角最小，按钮与搜索框略圆。卡片和网址框共用较大圆角，封面沿卡片边缘裁切。线性图标采用圆头、圆角连接。

## Components

- **首次收藏**用原作 `ui/public/hamster.svg`。输入后，来源、分类、标签或重复提示占用示例链接的位置。
- **搜索**在 macOS 显示 ⌘ K，Windows 显示 Ctrl+K。聚焦后隐藏快捷键，输入框转白并显示紫色描边。
- **收藏卡片**点击打开详情。悬停或键盘聚焦时显示星标和外部打开按钮，已加星的标记始终可见。无预览图时用站点标志或分类图标。
- **剪贴板提醒**显示来源、域名、路径和分类，保留「忽略」与「收藏」。网址省略查询参数和片段。
- **AI 配置**从侧栏或设置进入。首次打开时直接展示表单，地址下方预览完整请求地址。保存后显示服务列表，用勾选图标和文字标记当前服务。
- **一句话总结**在收藏卡片标题下方显示，最多两行。详情中将总结与网页描述分开，提供模型名称、发送内容说明及重试操作。
- **视频收藏**按原比例展示静态封面，空白处使用模糊背景。缺少封面时显示场记板图标和来源。详情标注文案出处，允许用户补充文案和封面，并提供「打开原视频」。

## Do's and Don'ts

- **Do** 为键盘操作保留可见焦点。系统开启减少动态效果时关闭过渡和动画。
- **Do** 在解析失败时说明链接已保留，并允许用户检查分类和标签。
- **Don't** 仅靠颜色区分分类或选中状态。
- **Don't** 在搜索无结果或分类为空时重复首屏插图。用对应图标和可执行的下一步提示。
