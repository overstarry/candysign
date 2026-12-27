# CandySign 发布手册

本文档只覆盖桌面客户端的 Windows 发布流程。macOS 打包见 [desktop/README.md](desktop/README.md)。

## 1. 准备发布

1. 确认 `desktop/Cargo.toml` 中的版本符合 [SemVer](https://semver.org/)，且三段版本号完整。发布 MSI 依赖固定 `UpgradeCode` 做升级，已发布的版本号不可重复使用。
2. 运行完整检查：

```sh
cargo fmt --check --manifest-path desktop/Cargo.toml
cargo clippy --locked --manifest-path desktop/Cargo.toml --all-targets --features ui-tests -- -D warnings
cargo test --locked --manifest-path desktop/Cargo.toml --features ui-tests
```

3. 在 Windows 上执行 `powershell scripts/build-windows.ps1`，确认 MSI 安装、新版 MSI 升级和卸载通过。测试升级时必须使用新的三段版本号。
4. 不提交 `dist/`、`desktop/target/`、PFX、密码、密钥或导出的私钥。

## 2. 代码签名

正式 Windows 产物必须由脚本签署。本机 PFX：

```powershell
powershell scripts/build-windows.ps1 `
  -CertificatePath "C:\secure\candysign-code-signing.pfx" `
  -CertificatePassword "<password>"
```

证书在 Windows 证书存储中时：

```powershell
powershell scripts/build-windows.ps1 -CertificateSubject "CandySign" -CertificateStore My
```

脚本要求 `signtool.exe`，签署可执行文件和 MSI，使用 SHA-256 摘要和 RFC 3161 时间戳。首选 DigiCert 时间戳服务，失败后自动尝试 Sectigo。签名后自动执行 `signtool verify /pa /all`，并将结果和 SHA-256 写入 `dist/windows-signing-manifest.json`。

本地测试或 CI 无证书时可显式传入 `-SkipSigning`；该产物只能在内部测试，不能作为正式下载入口。

## 3. CI Secret

在 GitHub 仓库 `Settings > Secrets and variables > Actions` 配置：

| Secret | 内容 |
| --- | --- |
| `WINDOWS_PFX_BASE64` | PFX 证书的 Base64 文本，可执行 `certutil -encode file.pfx file.b64` 后复制正文；不要提交 `.b64` 文件。 |
| `WINDOWS_PFX_PASSWORD` | PFX 私钥密码。 |

CI 会把 Secret 写入 runner 临时目录、传给签名脚本、签署完成后立即删除临时 PFX。Secret 应使用细粒度环境或保护区，避免在 fork PR 中暴露。更安全的方案是硬件令牌、Azure Trusted Signing、SignPath 或 CA 提供的 KMS/HSM 签名服务；接入时保持同一脚本契约和时间戳策略。

## 4. SmartScreen 与发布者声誉

- 使用公开可信 CA 签发的代码签名证书。自签名、过期证书或无时间戳产物仍会提示未知发布者，不能用于发布。
- 每次发布签署所有正式可执行文件和 MSI。时间戳保证证书过期后旧版本仍可验证。
- 保持生产签名密钥和测试密钥分离。生产密钥优先使用硬件令牌或托管签名服务。
- SmartScreen 会依据证书类型、证书历史、下载量和用户反馈建立声誉。EV 证书通常更快生效；OV 证书可能仍需要一段时间和安装量。签名不能保证零提示，首次发布更要监控反馈。
- 发布后执行：

```powershell
signtool verify /pa /all dist/CandySign-<版本>-x64/CandySign.exe
signtool verify /pa /all dist/CandySign-<版本>-x64.msi
Get-AuthenticodeSignature dist/CandySign-<版本>-x64.msi |
  Select-Object Status,StatusMessage,SignerCertificate
```

第一个命令针对便携包解压后的 `CandySign.exe`。确认 `Status` 为 `Valid`、时间戳存在、证书链和发布者名称正确后再上传发布资产。

## 5. 产物与发布记录

Windows 发布应包含：

- `CandySign-<版本>-x64.msi`
- `CandySign-<版本>-x64.zip`
- 两个 `.sha256` 文件
- `windows-signing-manifest.json`

GitHub Actions 会上传上述文件为 `candysign-windows-x64`。正式 release 需记录版本、签名证书主题、时间戳服务、SmartScreen 状态和升级测试结论。不要把 SHA-256 当作签名替代品；校验和用于检测传输损坏，Authenticode 用于验证发布者和内容完整性。
