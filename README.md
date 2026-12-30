# <img src="ui/public/mark.png" width="42" alt=""> 赛博仓鼠 · CyberHamster

![Downloads](https://img.shields.io/github/downloads/wqlttt/cyber-hamster/total)
[![非商业使用许可](https://img.shields.io/badge/license-PolyForm%20Noncommercial%201.0.0-blue)](LICENSE.md)

**有些标签页一直没关，只是怕以后找不到。**

赛博仓鼠是一个本地收藏夹。看到想留的文章、论文或视频，复制链接，点一下「收藏」，就可以放心关掉那一页。下次想看，记得几个字就能搜。

它住在 Mac 菜单栏或 Windows 系统托盘里。无需注册，收藏保存在你的电脑上。

**[下载 macOS 版](https://github.com/wqlttt/cyber-hamster/releases/latest/download/CyberHamster-macOS-universal.dmg)** · **[下载 Windows 版](https://github.com/wqlttt/cyber-hamster/releases/latest/download/CyberHamster-Windows-x64-Setup.exe)** · [官网](https://wqlttt.github.io/cyber-hamster/) · [更新了什么](https://github.com/wqlttt/cyber-hamster/releases/latest) · [反馈问题](https://github.com/wqlttt/cyber-hamster/issues)

[![赛博仓鼠的收藏夹，按旅行、配色灵感和周末书单收好喜欢的网页](docs/collection.webp)](https://wqlttt.github.io/cyber-hamster/)

## 开始使用

打开仓鼠，试着复制一下[赛博仓鼠官网](https://wqlttt.github.io/cyber-hamster/)的网址。屏幕角落会探出一只小仓鼠。

<img src="docs/clip.webp" width="348" alt="小仓鼠询问是否收藏赛博仓鼠官网，提供忽略和收藏两个按钮">

点「收藏」才会保存。只是复制给朋友？不用理它，提醒会自己消失。

**只记得几个字？** 在仓鼠里按 ⌘K 或 Ctrl+K，搜标题、笔记里的词，或者直接打拼音首字母。比如输入 `sbcs` 就能找到「赛博仓鼠」。

**准备出门旅行？** 建个「下一次旅行」收藏集，把攻略、民宿和餐厅拖进去。左侧的分类也能自己起名、合并和拖动排序。

**已经攒了几百条书签？** 在「添加链接 → 批量导入」里选浏览器导出的书签文件，或直接粘贴一张 Markdown 表格。先看一遍，勾选想留下的就好。

## 昨天读了半小时的那篇论文，在哪儿？

装上 [Chrome 插件](guides/usage.md#浏览器收藏与阅读记录)，点网页边的小仓鼠，再点「开始记录」。下次忘了论文标题，打开「阅读最久」，就能按阅读时长找回看过的网页和在线 PDF。勾选几篇，点「导入仓鼠」，一起收进收藏夹。

计时默认暂停。开启后，切走窗口、锁屏或连续两分钟没操作，计时就会暂停。即使不开计时，也可以把鼠标停在链接上，直接点小仓鼠收藏，不用先打开网页。

## 可选的一句话总结

翻到几个月前的收藏，想不起当初为什么存它？在「AI 配置」里接入自己的模型服务，打开收藏点「生成总结」，就能在卡片上看到一句话摘要。也可以请 AI 按你设好的分类整理，先看看建议，再决定用哪些。

收藏、搜索和手动整理都不需要 AI。[如何配置 AI，哪些内容会发给模型](guides/usage.md#可选的一句话总结)

## 本地数据及隐私

收藏不会自动同步到其他设备。要换电脑，在「设置 → 数据管理 → 备份与恢复」里导出备份，再到新电脑导入。备份包含笔记和封面，请妥善保管。

「剪贴板提醒」和「联网解析」默认开启，可以分别关闭。联网解析会访问收藏的网页和封面来源。浏览器阅读记录保存在浏览器里，只有你勾选导入的条目才会进入收藏库。[查看隐私说明](guides/usage.md#本地数据及隐私)

## 下载与更新

支持 macOS 12 及以上版本和 Windows 10 / 11 x64。Mac 版尚未经 Apple 公证，Windows 版尚未签名，首次打开时可能出现系统提示。

从 v0.6.2 起，Mac 版和 Windows 安装版可以在「设置 → 检查更新」里直接升级。使用免安装版或旧版本的朋友，请看[更新说明](guides/usage.md#如何更新)。

[安装说明与免安装版](guides/usage.md#下载) · [使用指南](guides/usage.md) · [开发与发布](guides/development.md) · [所有版本](https://github.com/wqlttt/cyber-hamster/releases)

## 使用许可

源码可见，限非商业使用。你可以学习、修改和分享，未经授权不得出售原版或修改版，也不得用它提供收费服务。详见 [PolyForm Noncommercial License 1.0.0 与适用范围](LICENSE.md)。

感谢 [@owlzo](https://github.com/wqlttt/cyber-hamster/pull/1) 为浏览器插件贡献了悬停收藏、编辑和撤销功能。
