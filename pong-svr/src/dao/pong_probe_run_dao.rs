use robotech::macros::dao;

/// 历史 DAO；服务层跳过通用写接口。
#[dao(
    like_columns: [Column::TargetCode, Column::TargetName, Column::ErrorMsg],
)]
pub struct PongProbeRunDao;
